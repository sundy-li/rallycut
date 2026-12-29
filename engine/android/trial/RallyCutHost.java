package org.rallycut.trial;

import android.app.Activity;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.ContentValues;
import android.content.Context;
import android.content.Intent;
import android.database.Cursor;
import android.graphics.Bitmap;
import android.media.MediaMetadataRetriever;
import android.net.Uri;
import android.os.Build;
import android.os.Environment;
import android.os.Handler;
import android.os.Looper;
import android.os.ParcelFileDescriptor;
import android.provider.MediaStore;
import android.provider.OpenableColumns;
import android.util.Log;
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.text.SimpleDateFormat;
import java.util.*;
import java.util.concurrent.*;
import java.util.concurrent.atomic.AtomicReference;
import org.json.*;
import org.rallycut.engine.LocalVideo;

/**
 * Android host for the shared React workbench. Mirrors the desktop App binding
 * while delegating inference and edit planning to the same Rust core.
 */
final class RallyCutHost {
    interface Emitter {
        void emit(String name, JSONObject payload);
    }

    interface Picker {
        void picked(Uri[] uris);
        void cancelled();
    }

    private final Activity activity;
    private final Emitter emitter;
    private final ExecutorService jobs = Executors.newSingleThreadExecutor(r -> {
        Thread t = new Thread(r, "RallyCut-host");
        t.setDaemon(true);
        return t;
    });
    private final Handler ui = new Handler(Looper.getMainLooper());
    private final File model;
    private final String runtime;
    private final File projectDir;
    private final File mediaDir;

    private JSONObject project;
    private String projectPath = "";
    private final ArrayDeque<String> undo = new ArrayDeque<>();
    private final ArrayDeque<String> redo = new ArrayDeque<>();
    private JSONObject job;
    private LocalVideo activeSession;
    private MovieExport movie;
    private volatile boolean cancelled;
    private int pickSeq = 1000;
    final Map<Integer, Picker> pickers = new ConcurrentHashMap<>();

    RallyCutHost(Activity activity, Emitter emitter) {
        this.activity = activity;
        this.emitter = emitter;
        this.runtime = activity.getApplicationInfo().nativeLibraryDir + "/libonnxruntime.so";
        this.model = new File(activity.getFilesDir(), ModelSource.FILE);
        this.projectDir = new File(activity.getFilesDir(), "projects");
        this.mediaDir = new File(activity.getFilesDir(), "media");
        this.projectDir.mkdirs();
        this.mediaDir.mkdirs();
        new File(activity.getFilesDir(), "BlurBall.onnx").delete();
    }

    int nextPick(Picker picker) {
        int code = ++pickSeq;
        pickers.put(code, picker);
        return code;
    }

    void finishPick(int code, Uri[] uris) {
        Picker picker = pickers.remove(code);
        if (picker == null) return;
        if (uris == null || uris.length == 0) picker.cancelled();
        else picker.picked(uris);
    }

    private void emit(String name, JSONObject payload) {
        ui.post(() -> emitter.emit(name, payload));
    }

    boolean modelReady() {
        return model.isFile() && LocalVideo.verifyModel(runtime, model.getAbsolutePath()) == 0;
    }

    String modelPath() {
        return model.getAbsolutePath();
    }

    File currentVideo() {
        try {
            JSONObject p = project;
            if (p == null) return null;
            String sourceId = p.optString("active_source_id", "");
            JSONObject source = findSource(p, sourceId);
            JSONObject video = source != null ? source.optJSONObject("video") : p.optJSONObject("video");
            if (video == null) return null;
            String path = video.optString("path", "");
            if (path.isEmpty()) return null;
            File f = new File(path);
            return f.isFile() ? f : null;
        } catch (JSONException e) {
            return null;
        }
    }

    File videoFor(String projectId, String sourceId) {
        synchronized (this) {
            try {
                if (project == null || (projectId != null && !projectId.equals(project.optString("id"))))
                    return null;
                String id = sourceId == null || sourceId.isEmpty()
                        ? project.optString("active_source_id", "") : sourceId;
                JSONObject source = findSource(project, id);
                JSONObject video = source != null ? source.optJSONObject("video") : project.optJSONObject("video");
                if (video == null) return null;
                File file = new File(video.optString("path", ""));
                return file.isFile() ? file : null;
            } catch (JSONException e) {
                return null;
            }
        }
    }

    void close() {
        cancelled = true;
        LocalVideo session = activeSession;
        if (session != null) session.cancel();
        if (movie != null) movie.cancel();
        jobs.shutdownNow();
    }

    // ---------------------------------------------------------------- state

    JSONObject setupState() throws JSONException {
        return new JSONObject()
                .put("state", "ready")
                .put("platform", "android")
                .put("runtime_mode", "native")
                .put("step", "模型已就绪")
                .put("message", "RallyBall S1617 · 本机分析")
                .put("detail", "所有视频仅在设备本地处理")
                .put("progress", 1);
    }

    synchronized JSONObject getState() throws JSONException {
        JSONObject state = new JSONObject();
        state.put("project", project);
        state.put("project_path", projectPath);
        state.put("dependencies", new JSONObject().put("model", true).put("engine", true));
        state.put("error", "");
        state.put("setup", setupState());
        state.put("can_undo", !undo.isEmpty());
        state.put("can_redo", !redo.isEmpty());
        if (project != null && job != null) project.put("job", job);
        return state;
    }

    synchronized JSONObject refreshDependencies() throws JSONException {
        return getState();
    }

    synchronized JSONArray listRecentProjects() {
        JSONArray rows = new JSONArray();
        File[] files = projectDir.listFiles((dir, name) -> name.endsWith("-rallycut.json"));
        if (files == null) return rows;
        Arrays.sort(files, Comparator.comparingLong(File::lastModified).reversed());
        for (File file : files) {
            try {
                JSONObject p = readJson(file);
                JSONObject row = new JSONObject()
                        .put("path", file.getAbsolutePath())
                        .put("name", p.optString("name", file.getName()))
                        .put("video_name", p.optJSONObject("video") == null ? "" : p.optJSONObject("video").optString("name", ""))
                        .put("updated_at", p.optString("updated_at", iso(file.lastModified())))
                        .put("opened_at", iso(file.lastModified()))
                        .put("duration", p.optJSONObject("video") == null ? 0 : p.optJSONObject("video").optDouble("duration", 0))
                        .put("rallies", p.optJSONArray("rallies") == null ? 0 : p.optJSONArray("rallies").length())
                        .put("sources", p.optJSONArray("sources") == null ? 1 : p.optJSONArray("sources").length())
                        .put("analyzed", p.optJSONObject("analysis") != null)
                        .put("available", currentVideoAvailable(p));
                rows.put(row);
            } catch (Exception ignored) {
            }
        }
        return rows;
    }

    private static boolean currentVideoAvailable(JSONObject p) {
        try {
            JSONObject v = p.optJSONObject("video");
            return v != null && !v.optString("path", "").isEmpty() && new File(v.getString("path")).isFile();
        } catch (Exception e) {
            return false;
        }
    }

    // ------------------------------------------------------------- picking

    private Uri pick(String type, String title) throws InterruptedException {
        AtomicReference<Uri> chosen = new AtomicReference<>();
        CountDownLatch latch = new CountDownLatch(1);
        int code = nextPick(new Picker() {
            public void picked(Uri[] uris) { chosen.set(uris[0]); latch.countDown(); }
            public void cancelled() { latch.countDown(); }
        });
        ui.post(() -> {
            try {
                Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT)
                        .addCategory(Intent.CATEGORY_OPENABLE).setType(type);
                if (Build.VERSION.SDK_INT >= 26) intent.putExtra(Intent.EXTRA_TITLE, title);
                activity.startActivityForResult(intent, code);
            } catch (Exception e) {
                Log.w("RallyCut", "Picker failed", e);
                latch.countDown();
            }
        });
        if (!latch.await(10, TimeUnit.MINUTES)) throw new InterruptedException("文件选择超时");
        return chosen.get();
    }

    private File importToPrivate(Uri uri, String suffix) throws IOException, InterruptedException {
        String name = displayName(uri);
        String hash = sha256Prefix(uri, name);
        File dest = new File(mediaDir, hash + suffix);
        if (dest.isFile() && dest.length() > 0) return dest;
        File part = new File(mediaDir, hash + ".part");
        try (InputStream in = activity.getContentResolver().openInputStream(uri);
             FileOutputStream out = new FileOutputStream(part)) {
            if (in == null) throw new IOException("无法读取所选文件");
            byte[] buffer = new byte[131072];
            for (int n; (n = in.read(buffer)) != -1; ) {
                if (cancelled) throw new InterruptedException();
                out.write(buffer, 0, n);
            }
            out.getFD().sync();
        }
        if (!part.renameTo(dest)) {
            part.delete();
            throw new IOException("无法保存本地副本");
        }
        return dest;
    }

    private String displayName(Uri uri) {
        try (Cursor c = activity.getContentResolver().query(uri, null, null, null, null)) {
            if (c != null && c.moveToFirst()) {
                int idx = c.getColumnIndex(OpenableColumns.DISPLAY_NAME);
                if (idx >= 0) return c.getString(idx);
            }
        } catch (Exception ignored) {
        }
        String last = uri.getLastPathSegment();
        return last == null ? "video.mp4" : last;
    }

    private static String sha256Prefix(Uri uri, String name) throws IOException {
        byte[] hash;
        try {
            hash = MessageDigest.getInstance("SHA-256")
                    .digest((name + ":" + uri.toString()).getBytes(StandardCharsets.UTF_8));
        } catch (java.security.NoSuchAlgorithmException e) {
            throw new IOException("缺少 SHA-256", e);
        }
        StringBuilder hex = new StringBuilder();
        for (byte b : hash) hex.append(String.format("%02x", b));
        return hex.substring(0, 20);
    }

    private static String extension(String name) {
        int dot = name.lastIndexOf('.');
        if (dot > 0 && dot < name.length() - 1) {
            String ext = name.substring(dot).toLowerCase(Locale.ROOT);
            if (ext.matches("\\.[a-z0-9]{2,5}")) return ext;
        }
        return ".mp4";
    }

    // ------------------------------------------------------------- projects

    private JSONObject blankProject(String name, JSONObject video, String id) throws JSONException {
        long now = System.currentTimeMillis();
        JSONObject p = new JSONObject()
                .put("schema_version", 2)
                .put("id", id)
                .put("name", name)
                .put("video", video)
                .put("raw_rallies", new JSONArray())
                .put("rallies", new JSONArray())
                .put("rules", new JSONObject().put("pre_roll", 0.5).put("post_roll", 0.8).put("min_duration", 6))
                .put("export_settings", defaultExport())
                .put("model", "rallyball-s1617")
                .put("manual_timeline", false)
                .put("tracks", new JSONArray())
                .put("analysis", JSONObject.NULL)
                .put("updated_at", new SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ss'Z'", Locale.ROOT).format(new Date(now)));
        p.put("sources", new JSONArray().put(sourceOf(video)));
        p.put("active_source_id", video.optString("fingerprint", "source-1"));
        return p;
    }

    private static JSONObject defaultExport() throws JSONException {
        return new JSONObject()
                .put("codec", "h264")
                .put("encoder", "auto")
                .put("bit_rate", 4000000)
                .put("overlap", "merge")
                .put("show_trajectory", false)
                .put("show_rally_labels", false);
    }

    private static JSONObject sourceOf(JSONObject video) throws JSONException {
        return new JSONObject()
                .put("id", video.optString("fingerprint", "source-1"))
                .put("video", video)
                .put("raw_rallies", new JSONArray())
                .put("rallies", new JSONArray())
                .put("tracks", new JSONArray());
    }

    private static JSONObject findSource(JSONObject p, String id) throws JSONException {
        JSONArray sources = p.optJSONArray("sources");
        if (sources == null) return null;
        for (int i = 0; i < sources.length(); i++) {
            JSONObject s = sources.getJSONObject(i);
            if (s.optString("id").equals(id)) return s;
        }
        return null;
    }

    private static JSONObject activeSource(JSONObject p) throws JSONException {
        JSONObject source = findSource(p, p.optString("active_source_id"));
        if (source == null) {
            JSONArray sources = p.optJSONArray("sources");
            if (sources != null && sources.length() > 0) {
                source = sources.getJSONObject(0);
                p.put("active_source_id", source.optString("id"));
            }
        }
        return source;
    }

    private static JSONObject activeVideo(JSONObject p) throws JSONException {
        JSONObject source = activeSource(p);
        return source != null ? source.optJSONObject("video") : p.optJSONObject("video");
    }

    private static void syncActive(JSONObject p) throws JSONException {
        JSONObject source = activeSource(p);
        if (source == null) return;
        p.put("video", source.optJSONObject("video"));
        p.put("rallies", source.optJSONArray("rallies") == null ? new JSONArray() : source.optJSONArray("rallies"));
        p.put("raw_rallies", source.optJSONArray("raw_rallies") == null ? new JSONArray() : source.optJSONArray("raw_rallies"));
        p.put("tracks", source.optJSONArray("tracks") == null ? new JSONArray() : source.optJSONArray("tracks"));
        if (source.has("analysis")) p.put("analysis", source.opt("analysis"));
        else p.remove("analysis");
        p.put("manual_timeline", source.optBoolean("manual_timeline", false));
    }

    private void syncSourceFromProject(JSONObject p) throws JSONException {
        JSONObject source = activeSource(p);
        if (source == null) return;
        JSONObject video = p.optJSONObject("video");
        if (video != null) source.put("video", video);
        source.put("rallies", p.optJSONArray("rallies"));
        source.put("raw_rallies", p.optJSONArray("raw_rallies"));
        source.put("tracks", p.optJSONArray("tracks"));
        source.put("manual_timeline", p.optBoolean("manual_timeline", false));
        if (p.has("analysis")) source.put("analysis", p.opt("analysis"));
    }

    private static String iso(long millis) {
        return new SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ss'Z'", Locale.ROOT).format(new Date(millis));
    }

    private static JSONObject readJson(File file) throws IOException, JSONException {
        try (BufferedReader in = new BufferedReader(new InputStreamReader(new FileInputStream(file), StandardCharsets.UTF_8))) {
            StringBuilder text = new StringBuilder();
            for (String line; (line = in.readLine()) != null; ) text.append(line).append('\n');
            return new JSONObject(text.toString());
        }
    }

    private void saveProject() throws IOException, JSONException {
        if (project == null) return;
        project.remove("job");
        syncSourceFromProject(project);
        project.put("updated_at", new SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ss'Z'", Locale.ROOT).format(new Date()));
        if (projectPath.isEmpty()) {
            projectPath = new File(projectDir, project.getString("id") + "-rallycut.json").getAbsolutePath();
        }
        File target = new File(projectPath);
        File part = new File(projectDir, ".save-" + project.getString("id") + ".part");
        try (FileOutputStream out = new FileOutputStream(part)) {
            out.write(project.toString(2).getBytes(StandardCharsets.UTF_8));
            out.getFD().sync();
        }
        if (!part.renameTo(target)) throw new IOException("项目保存失败");
    }

    private void pushHistory() throws JSONException {
        if (project == null) return;
        project.remove("job");
        undo.add(project.toString());
        if (undo.size() > 40) undo.removeFirst();
        redo.clear();
    }

    private synchronized JSONObject applyEdit(Editor edit) throws Exception {
        if (project == null) throw new IOException("请先导入视频");
        pushHistory();
        edit.run();
        saveProject();
        // Frontend mutation APIs expect the Project, matching the desktop Wails bindings.
        return getState().getJSONObject("project");
    }

    private interface Editor {
        void run() throws Exception;
    }

    // ------------------------------------------------------------- bindings

    synchronized JSONObject createProject(String name) throws Exception {
        JSONObject emptyVideo = new JSONObject()
                .put("path", "").put("name", "").put("fingerprint", "")
                .put("duration", 0).put("width", 0).put("height", 0)
                .put("fps", 30).put("has_audio", false).put("codec", "")
                .put("bit_rate", 0).put("rotation", 0);
        project = blankProject(name, emptyVideo, "local-" + System.currentTimeMillis());
        projectPath = "";
        undo.clear();
        redo.clear();
        saveProject();
        return getState().getJSONObject("project");
    }

    synchronized JSONObject importVideos() throws Exception {
        if (!modelReady()) throw new IOException("模型尚未就绪");
        Uri[] uris = pickMany();
        if (uris.length == 0) return null;
        for (Uri uri : uris) {
            String name = displayName(uri);
            File local = importToPrivate(uri, extension(name));
            JSONObject video = probe(local, name);
            if (video == null) throw new IOException("无法读取视频元数据：" + name);
            if (project == null) {
                project = blankProject(stripExt(name), video, "local-" + System.currentTimeMillis());
                projectPath = "";
            } else {
                JSONArray sources = project.optJSONArray("sources");
                if (sources == null) sources = new JSONArray();
                boolean replacedEmpty = false;
                JSONObject current = project.optJSONObject("video");
                if (sources.length() == 1 && (current == null || current.optString("path", "").isEmpty())) {
                    sources.put(0, sourceOf(video));
                    replacedEmpty = true;
                } else {
                    sources.put(sourceOf(video));
                }
                project.put("sources", sources);
                project.put("active_source_id", video.getString("fingerprint"));
                if (replacedEmpty) project.put("name", stripExt(name));
                syncActive(project);
            }
            undo.clear();
            redo.clear();
            saveProject();
        }
        return getState().getJSONObject("project");
    }

    private Uri[] pickMany() throws InterruptedException {
        AtomicReference<List<Uri>> chosen = new AtomicReference<>(new ArrayList<>());
        CountDownLatch latch = new CountDownLatch(1);
        int code = nextPick(new Picker() {
            public void picked(Uri[] uris) { chosen.set(Arrays.asList(uris)); latch.countDown(); }
            public void cancelled() { latch.countDown(); }
        });
        ui.post(() -> {
            try {
                Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT)
                        .addCategory(Intent.CATEGORY_OPENABLE).setType("video/*")
                        .putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true);
                activity.startActivityForResult(intent, code);
            } catch (Exception e) {
                Log.w("RallyCut", "Video picker failed", e);
                latch.countDown();
            }
        });
        if (!latch.await(10, TimeUnit.MINUTES)) throw new InterruptedException("文件选择超时");
        List<Uri> list = chosen.get();
        return list.toArray(new Uri[0]);
    }

    private static String stripExt(String name) {
        int dot = name.lastIndexOf('.');
        return dot > 0 ? name.substring(0, dot) : name;
    }

    private JSONObject probe(File file, String name) throws Exception {
        MediaMetadataRetriever meta = new MediaMetadataRetriever();
        double duration = 0;
        int width = 0, height = 0, rotation = 0, fps = 0;
        boolean audio = false;
        String codec = "";
        long bitRate = 0;
        try {
            meta.setDataSource(file.getAbsolutePath());
            String ms = meta.extractMetadata(MediaMetadataRetriever.METADATA_KEY_DURATION);
            if (ms != null) duration = Double.parseDouble(ms) / 1000.0;
            String w = meta.extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_WIDTH);
            String h = meta.extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_HEIGHT);
            if (w != null) width = Integer.parseInt(w);
            if (h != null) height = Integer.parseInt(h);
            String r = meta.extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_ROTATION);
            if (r != null) rotation = Integer.parseInt(r);
            audio = "yes".equals(meta.extractMetadata(MediaMetadataRetriever.METADATA_KEY_HAS_AUDIO));
        } finally {
            meta.release();
        }
        android.media.MediaExtractor extractor = new android.media.MediaExtractor();
        try {
            extractor.setDataSource(file.getAbsolutePath());
            boolean hasVideo = false;
            for (int i = 0; i < extractor.getTrackCount(); i++) {
                android.media.MediaFormat fmt = extractor.getTrackFormat(i);
                String mime = fmt.getString(android.media.MediaFormat.KEY_MIME);
                if (mime != null && mime.startsWith("audio/")) audio = true;
                if (mime != null && mime.startsWith("video/")) {
                    hasVideo = true;
                    if (duration <= 0 && fmt.containsKey(android.media.MediaFormat.KEY_DURATION))
                        duration = fmt.getLong(android.media.MediaFormat.KEY_DURATION) / 1e6;
                    if (fps <= 0 && fmt.containsKey(android.media.MediaFormat.KEY_FRAME_RATE))
                        fps = fmt.getInteger(android.media.MediaFormat.KEY_FRAME_RATE);
                    if (fmt.containsKey(android.media.MediaFormat.KEY_BIT_RATE))
                        bitRate = fmt.getInteger(android.media.MediaFormat.KEY_BIT_RATE);
                    codec = fmt.getString(android.media.MediaFormat.KEY_MIME);
                }
            }
            if (!hasVideo || duration <= 0) return null;
        } finally {
            extractor.release();
        }
        return new JSONObject()
                .put("path", file.getAbsolutePath())
                .put("name", name)
                .put("fingerprint", file.getName().replaceFirst("\\.[^.]+$", ""))
                .put("duration", duration)
                .put("width", width)
                .put("height", height)
                .put("fps", fps > 0 ? fps : 30)
                .put("has_audio", audio)
                .put("codec", "null".equals(codec) ? "" : codec)
                .put("bit_rate", bitRate)
                .put("rotation", rotation);
    }

    synchronized JSONObject renameProject(String name) throws Exception {
        return applyEdit(() -> project.put("name", name));
    }

    synchronized JSONObject undo() throws Exception {
        if (project == null) return null;
        if (undo.isEmpty()) return getState().getJSONObject("project");
        redo.add(project.toString());
        project = new JSONObject(undo.removeLast());
        saveProject();
        return getState().getJSONObject("project");
    }

    synchronized JSONObject redo() throws Exception {
        if (project == null) return null;
        if (redo.isEmpty()) return getState().getJSONObject("project");
        undo.add(project.toString());
        project = new JSONObject(redo.removeLast());
        saveProject();
        return getState().getJSONObject("project");
    }

    synchronized JSONObject selectSource(String id) throws Exception {
        return applyEdit(() -> {
            JSONObject source = findSource(project, id);
            if (source == null) throw new IOException("素材不存在");
            project.put("active_source_id", id);
            syncActive(project);
        });
    }

    synchronized JSONObject reorderSources(String[] ids) throws Exception {
        return applyEdit(() -> {
            JSONArray sources = project.optJSONArray("sources");
            if (sources == null) return;
            Map<String, JSONObject> byId = new HashMap<>();
            for (int i = 0; i < sources.length(); i++) {
                JSONObject s = sources.getJSONObject(i);
                byId.put(s.optString("id"), s);
            }
            JSONArray next = new JSONArray();
            for (String id : ids) if (byId.containsKey(id)) next.put(byId.get(id));
            for (int i = 0; i < sources.length(); i++) {
                JSONObject s = sources.getJSONObject(i);
                if (!next.toString().contains(s.optString("id"))) next.put(s);
            }
            project.put("sources", next);
        });
    }

    synchronized JSONObject removeSource(String id) throws Exception {
        return applyEdit(() -> {
            JSONArray sources = project.optJSONArray("sources");
            if (sources == null || sources.length() <= 1) throw new IOException("不能删除最后一个素材");
            JSONArray next = new JSONArray();
            for (int i = 0; i < sources.length(); i++) {
                JSONObject s = sources.getJSONObject(i);
                if (!s.optString("id").equals(id)) next.put(s);
            }
            project.put("sources", next);
            if (id.equals(project.optString("active_source_id")))
                project.put("active_source_id", next.getJSONObject(0).optString("id"));
            syncActive(project);
        });
    }

    synchronized JSONObject openProjectFile() throws Exception {
        Uri uri = pick("*/*", "打开 RallyCut 项目");
        if (uri == null) return null;
        return openProjectUri(uri);
    }

    synchronized JSONObject openRecentProject(String path) throws Exception {
        File file = new File(path);
        if (!file.isFile()) throw new IOException("项目文件不存在");
        return loadProject(file);
    }

    private JSONObject openProjectUri(Uri uri) throws Exception {
        File tmp = File.createTempFile("rallycut-open-", ".json", activity.getCacheDir());
        try (InputStream in = activity.getContentResolver().openInputStream(uri);
             OutputStream out = new FileOutputStream(tmp)) {
            if (in == null) throw new IOException("无法读取项目文件");
            byte[] buffer = new byte[65536];
            for (int n; (n = in.read(buffer)) != -1; ) out.write(buffer, 0, n);
        }
        return loadProject(tmp);
    }

    private JSONObject loadProject(File file) throws Exception {
        JSONObject p = readJson(file);
        if (!p.has("rallies") || !p.has("video")) throw new IOException("不是有效的 RallyCut 项目文件");
        p.remove("job");
        pushHistory();
        project = p;
        projectPath = new File(file.getParentFile(), p.optString("id", "project") + "-rallycut.json").getAbsolutePath();
        // Older Android builds only persisted the manual table on the top-level
        // video; migrate it into the active source before source data wins.
        JSONObject source = activeSource(p);
        JSONObject sourceVideo = source == null ? null : source.optJSONObject("video");
        JSONObject topVideo = p.optJSONObject("video");
        if (source != null && topVideo != null && topVideo.has("table")
                && (sourceVideo == null || !sourceVideo.has("table"))) {
            if (sourceVideo == null) source.put("video", topVideo);
            else sourceVideo.put("table", topVideo.opt("table"));
        }
        syncActive(project);
        if (!file.getAbsolutePath().equals(projectPath)) saveProject();
        return getState().getJSONObject("project");
    }

    synchronized void deleteProject(String path) throws Exception {
        File file = new File(path);
        if (file.isFile() && !file.delete()) throw new IOException("无法删除项目");
        if (file.getAbsolutePath().equals(projectPath)) {
            project = null;
            projectPath = "";
            undo.clear();
            redo.clear();
        }
    }

    synchronized String saveProjectAs() throws Exception {
        if (project == null) throw new IOException("请先导入视频");
        byte[] bytes = project.toString(2).getBytes(StandardCharsets.UTF_8);
        String title = project.optString("name", "rallycut") + "-rallycut.json";
        AtomicReference<byte[]> pending = new AtomicReference<>(bytes);
        AtomicReference<Uri> target = new AtomicReference<>();
        CountDownLatch latch = new CountDownLatch(1);
        int code = nextPick(new Picker() {
            public void picked(Uri[] uris) { target.set(uris[0]); latch.countDown(); }
            public void cancelled() { latch.countDown(); }
        });
        ui.post(() -> {
            try {
                activity.startActivityForResult(new Intent(Intent.ACTION_CREATE_DOCUMENT)
                        .addCategory(Intent.CATEGORY_OPENABLE).setType("application/json")
                        .putExtra(Intent.EXTRA_TITLE, title), code);
            } catch (Exception e) {
                latch.countDown();
            }
        });
        if (!latch.await(10, TimeUnit.MINUTES)) throw new InterruptedException("保存取消");
        if (target.get() == null) return "";
        try (OutputStream out = activity.getContentResolver().openOutputStream(target.get(), "wt")) {
            if (out == null) throw new IOException("无法写入目标文件");
            out.write(pending.get());
        }
        return target.get().toString();
    }

    synchronized JSONObject updateTimeline(JSONArray rallies, JSONObject rules) throws Exception {
        return applyEdit(() -> {
            project.put("rallies", rallies);
            project.put("raw_rallies", rallies);
            if (rules != null) project.put("rules", rules);
            project.put("manual_timeline", true);
            syncSourceFromProject(project);
        });
    }

    synchronized JSONObject setExportSettings(JSONObject settings) throws Exception {
        return applyEdit(() -> {
            JSONObject merged = defaultExport();
            Iterator<String> keys = settings.keys();
            while (keys.hasNext()) {
                String key = keys.next();
                merged.put(key, settings.opt(key));
            }
            project.put("export_settings", merged);
        });
    }

    private static double[] validateTable(double[] bounds) throws IOException {
        if (bounds == null || bounds.length == 0) return null;
        if (bounds.length != 4) throw new IOException("手动球桌范围无效，请重新标记");
        for (double v : bounds) {
            if (!Double.isFinite(v) || v < 0 || v > 1) throw new IOException("手动球桌范围无效，请重新标记");
        }
        if (bounds[0] >= bounds[2] || bounds[1] >= bounds[3]) throw new IOException("手动球桌范围无效，请重新标记");
        return bounds.clone();
    }

    private static double[] tableBounds(JSONObject video) throws IOException {
        if (video == null) return null;
        JSONArray table = video.optJSONArray("table");
        if (table == null || table.length() == 0) return null;
        if (table.length() != 4) throw new IOException("手动球桌范围无效，请重新标记");
        double[] bounds = new double[4];
        for (int i = 0; i < 4; i++) bounds[i] = table.optDouble(i, Double.NaN);
        return validateTable(bounds);
    }

    synchronized JSONObject setTable(double[] bounds) throws Exception {
        double[] valid = validateTable(bounds);
        return applyEdit(() -> {
            JSONObject video = project.optJSONObject("video");
            if (video == null) throw new IOException("没有视频");
            if (valid == null) video.remove("table");
            else video.put("table", jsonArray(valid));
            syncSourceFromProject(project);
        });
    }

    synchronized JSONObject splitRallies(String[] ids, double at) throws Exception {
        return applyEdit(() -> {
            JSONArray rallies = project.optJSONArray("rallies");
            if (rallies == null) return;
            Set<String> selected = new HashSet<>(Arrays.asList(ids));
            JSONArray next = new JSONArray();
            for (int i = 0; i < rallies.length(); i++) {
                JSONObject r = rallies.getJSONObject(i);
                if (!selected.contains(r.optString("id")) || at <= r.optDouble("start") || at >= r.optDouble("end")) {
                    next.put(r);
                    continue;
                }
                JSONObject left = new JSONObject(r.toString());
                left.put("end", at);
                left.put("edited", true);
                JSONObject right = new JSONObject(r.toString());
                right.put("id", "manual-" + UUID.randomUUID());
                right.put("start", at);
                right.put("edited", true);
                next.put(left).put(right);
            }
            project.put("rallies", next);
            project.put("manual_timeline", true);
            syncSourceFromProject(project);
        });
    }

    synchronized JSONObject mergeRallies(String[] ids) throws Exception {
        return applyEdit(() -> {
            JSONArray rallies = project.optJSONArray("rallies");
            if (rallies == null) return;
            Set<String> selected = new HashSet<>(Arrays.asList(ids));
            JSONArray next = new JSONArray();
            JSONObject merged = null;
            for (int i = 0; i <= rallies.length(); i++) {
                JSONObject r = i < rallies.length() ? rallies.getJSONObject(i) : null;
                boolean in = r != null && selected.contains(r.optString("id"));
                if (in) {
                    if (merged == null) {
                        merged = new JSONObject(r.toString());
                        merged.put("edited", true);
                    } else {
                        merged.put("end", Math.max(merged.optDouble("end"), r.optDouble("end")));
                    }
                } else {
                    if (merged != null) {
                        next.put(merged);
                        merged = null;
                    }
                    if (r != null) next.put(r);
                }
            }
            project.put("rallies", next);
            project.put("manual_timeline", true);
            syncSourceFromProject(project);
        });
    }

    synchronized JSONObject useAnalysisCandidates() throws Exception {
        return applyEdit(() -> {
            JSONArray raw = project.optJSONArray("raw_rallies");
            project.put("rallies", raw == null ? new JSONArray() : raw);
            project.put("manual_timeline", false);
            syncSourceFromProject(project);
        });
    }

    // ------------------------------------------------------------- analysis

    synchronized JSONObject startAnalysis(boolean fresh) throws Exception {
        if (!modelReady()) throw new IOException("模型尚未就绪");
        if (project == null || currentVideo() == null) throw new IOException("请先导入视频");
        if (job != null && "running".equals(job.optString("status")))
            throw new IOException("已有任务正在运行");
        cancelled = false;
        JSONObject j = new JSONObject()
                .put("id", "analysis-" + System.currentTimeMillis())
                .put("kind", "analysis")
                .put("status", "running")
                .put("progress", 0)
                .put("message", "正在准备模型和音频…")
                .put("processed_seconds", 0);
        job = j;
        emit("job:update", j);
        jobs.execute(() -> runAnalysis(j, fresh));
        return new JSONObject(j.toString());
    }

    synchronized void cancelJob() {
        cancelled = true;
        LocalVideo session = activeSession;
        if (session != null) session.cancel();
        if (movie != null) movie.cancel();
        if (job != null) {
            try {
                job.put("status", "cancelling").put("message", "正在取消…");
                emit("job:update", job);
            } catch (JSONException ignored) {
            }
        }
    }

    private void runAnalysis(JSONObject j, boolean fresh) {
        long started = System.currentTimeMillis();
        File video = null;
        double[] table = null;
        try {
            synchronized (this) {
                video = currentVideo();
                if (project != null) table = tableBounds(activeVideo(project));
            }
            if (video == null) throw new IOException("原视频不存在");
            try (ParcelFileDescriptor fd = ParcelFileDescriptor.open(video, ParcelFileDescriptor.MODE_READ_ONLY);
                 LocalVideo session = new LocalVideo(runtime, modelPath())) {
                synchronized (this) {
                    activeSession = session;
                }
                double[] duration = {0};
                byte[] data = session.analyze(fd.getFileDescriptor(), table, (pts, dur) -> {
                    duration[0] = dur / 1e6;
                    double progress = Math.min(0.99, pts * 1.0 / Math.max(1, dur));
                    synchronized (this) {
                        try {
                            job = new JSONObject(j.toString())
                                    .put("progress", progress)
                                    .put("processed_seconds", pts / 1e6)
                                    .put("message", "分析中 " + (int) (progress * 100) + "%");
                            emit("job:update", job);
                            emit("analysis:stream", new JSONObject()
                                    .put("job_id", j.getString("id"))
                                    .put("processed_seconds", pts / 1e6));
                        } catch (JSONException ignored) {
                        }
                    }
                });
                if (data == null) throw new IOException("分析结果为空");
                JSONObject result = new JSONObject(new String(data, StandardCharsets.UTF_8));
                synchronized (this) {
                    if (cancelled) {
                        job = new JSONObject(j.toString()).put("status", "cancelled").put("message", "已取消");
                        emit("job:update", job);
                        return;
                    }
                    applyResult(result, duration[0], fresh);
                    JSONObject done = new JSONObject()
                            .put("id", j.getString("id"))
                            .put("kind", "analysis")
                            .put("status", "completed")
                            .put("progress", 1)
                            .put("message", "分析完成 · " + result.optInt("sampled_frames") + " 帧")
                            .put("elapsed_seconds", (System.currentTimeMillis() - started) / 1000.0);
                    job = done;
                    emit("job:update", done);
                }
            }
        } catch (Exception | LinkageError e) {
            synchronized (this) {
                try {
                    job = new JSONObject()
                            .put("id", j.optString("id"))
                            .put("kind", "analysis")
                            .put("status", cancelled ? "cancelled" : "failed")
                            .put("progress", 0)
                            .put("message", cancelled ? "已取消" : "处理失败：" + e.getMessage());
                    emit("job:update", job);
                } catch (JSONException ignored) {
                }
            }
            Log.e("RallyCut", "Analysis failed", e);
        } finally {
            synchronized (this) {
                activeSession = null;
            }
        }
    }

    private void applyResult(JSONObject result, double duration, boolean fresh) throws Exception {
        if (project == null) return;
        JSONArray machine = result.optJSONArray("rallies");
        if (machine == null) machine = new JSONArray();
        JSONArray preserved = new JSONArray();
        if (!fresh) {
            JSONArray existing = project.optJSONArray("rallies");
            if (existing != null && !project.optBoolean("manual_timeline", false)) {
                for (int i = 0; i < existing.length(); i++) {
                    JSONObject r = existing.getJSONObject(i);
                    if (r.optString("id").startsWith("manual-") || r.optBoolean("edited"))
                        preserved.put(r);
                }
            }
        }
        JSONArray combined = new JSONArray();
        for (int i = 0; i < preserved.length(); i++) combined.put(preserved.get(i));
        for (int i = 0; i < machine.length(); i++) combined.put(machine.get(i));
        sortByStart(combined);
        project.put("raw_rallies", machine);
        project.put("rallies", combined);
        project.put("tracks", result.optJSONArray("tracks") == null ? new JSONArray() : result.optJSONArray("tracks"));
        JSONObject summary = new JSONObject()
                .put("method", "rallyball-s1617")
                .put("sampled_frames", result.optInt("sampled_frames"))
                .put("detection_frames", result.optInt("detection_frames"))
                .put("decoded_frames", result.optInt("sampled_frames"))
                .put("track_count", result.optJSONArray("tracks") == null ? 0 : result.optJSONArray("tracks").length())
                .put("elapsed_seconds", 0)
                .put("audio_impacts", result.optInt("audio_impacts"))
                .put("rally_events", result.optJSONArray("rally_events") == null ? new JSONArray() : result.optJSONArray("rally_events"))
                .put("warnings", new JSONArray())
                .put("geometry_available", false)
                .put("scene_changes", 0);
        JSONObject filter = result.optJSONObject("table_filter");
        if (filter != null) {
            JSONArray used = filter.optJSONArray("table_used");
            if (used != null && used.length() == 4) summary.put("table_bounds", used);
            summary.put("table_mode", used != null && used.length() == 4 ? "optional" : "off");
        } else {
            summary.put("table_mode", "off");
        }
        project.put("analysis", summary);
        syncSourceFromProject(project);
        saveProject();
    }

    private static void sortByStart(JSONArray rallies) throws JSONException {
        List<JSONObject> items = new ArrayList<>();
        for (int i = 0; i < rallies.length(); i++) items.add(rallies.getJSONObject(i));
        items.sort(Comparator.comparingDouble(r -> r.optDouble("start")));
        JSONArray sorted = new JSONArray();
        for (JSONObject r : items) sorted.put(r);
        for (int i = 0; i < rallies.length(); i++) rallies.put(i, sorted.get(i));
    }

    // -------------------------------------------------------------- export

    synchronized JSONObject exportHighlights() throws Exception {
        if (project == null) throw new IOException("请先导入视频");
        File video = currentVideo();
        if (video == null) throw new IOException("原视频不存在");
        JSONObject settings = project.optJSONObject("export_settings");
        if (settings == null) settings = defaultExport();
        JSONObject rules = project.optJSONObject("rules");
        double pre = rules == null ? 0.5 : rules.optDouble("pre_roll", 0.5);
        double post = rules == null ? 0.8 : rules.optDouble("post_roll", 0.8);
        double duration = project.optJSONObject("video").optDouble("duration", 0);
        JSONArray clips = selectedClips(pre, post, duration, settings);
        if (clips.length() == 0) throw new IOException("请先勾选至少一个有效回合");
        JSONObject planRequest = new JSONObject()
                .put("duration", duration)
                .put("pre_roll", pre)
                .put("post_roll", post)
                .put("rallies", project.optJSONArray("rallies"));
        byte[] planned = LocalVideo.plan(planRequest.toString().getBytes(StandardCharsets.UTF_8));
        if (planned == null) throw new IOException("无法生成剪辑计划");
        JSONArray segments = new JSONArray(new String(planned, StandardCharsets.UTF_8));
        if (segments.length() == 0) throw new IOException("剪辑计划为空");

        if (Build.VERSION.SDK_INT < 29) {
            savePlanFile(planRequest.put("segments", segments).toString(2).getBytes(StandardCharsets.UTF_8));
            JSONObject done = new JSONObject().put("id", "export-" + System.currentTimeMillis())
                    .put("kind", "export").put("status", "completed")
                    .put("progress", 1).put("message", "剪辑计划已保存 · JSON");
            job = done;
            emit("job:update", done);
            return done;
        }
        JSONObject j = new JSONObject().put("id", "export-" + System.currentTimeMillis())
                .put("kind", "export").put("status", "running")
                .put("progress", 0).put("message", "正在准备导出…");
        job = j;
        emit("job:update", j);
        movie = new MovieExport(activity, jobs, new MovieExport.Callback() {
            public void progress(int percent) {
                synchronized (RallyCutHost.this) {
                    try {
                        job = new JSONObject(j.toString()).put("progress", percent / 100.0)
                                .put("message", "正在导出 MP4 · " + percent + "%");
                        emit("job:update", job);
                    } catch (JSONException ignored) {
                    }
                }
            }
            public void done(String message) {
                synchronized (RallyCutHost.this) {
                    movie = null;
                    boolean ok = message.startsWith("已保存");
                    try {
                        job = new JSONObject(j.toString())
                                .put("status", ok ? "completed" : message.startsWith("已取消") ? "cancelled" : "failed")
                                .put("progress", ok ? 1 : 0)
                                .put("message", message);
                        emit("job:update", job);
                    } catch (JSONException ignored) {
                    }
                }
            }
        });
        movie.start(Uri.fromFile(video), segments);
        return new JSONObject(j.toString());
    }

    private JSONArray selectedClips(double pre, double post, double duration, JSONObject settings)
            throws JSONException {
        JSONArray rallies = project.optJSONArray("rallies");
        if (rallies == null) return new JSONArray();
        List<double[]> spans = new ArrayList<>();
        String overlap = settings.optString("overlap", "merge");
        for (int i = 0; i < rallies.length(); i++) {
            JSONObject r = rallies.getJSONObject(i);
            if (!r.optBoolean("selected", true) || r.optBoolean("invalid", false)) continue;
            double a = Math.max(0, r.optDouble("start") - pre);
            double b = Math.min(duration, r.optDouble("end") + post);
            if (b - a <= 0.1) continue;
            if (!"sequential".equals(overlap) && !spans.isEmpty()
                    && a <= spans.get(spans.size() - 1)[1]) {
                spans.get(spans.size() - 1)[1] = Math.max(spans.get(spans.size() - 1)[1], b);
            } else {
                spans.add(new double[]{a, b});
            }
        }
        spans.sort(Comparator.comparingDouble(s -> s[0]));
        JSONArray out = new JSONArray();
        for (double[] s : spans) out.put(new JSONObject().put("start", s[0]).put("end", s[1]));
        return out;
    }

    private void savePlanFile(byte[] bytes) throws Exception {
        AtomicReference<Uri> target = new AtomicReference<>();
        CountDownLatch latch = new CountDownLatch(1);
        int code = nextPick(new Picker() {
            public void picked(Uri[] uris) { target.set(uris[0]); latch.countDown(); }
            public void cancelled() { latch.countDown(); }
        });
        ui.post(() -> {
            try {
                activity.startActivityForResult(new Intent(Intent.ACTION_CREATE_DOCUMENT)
                        .addCategory(Intent.CATEGORY_OPENABLE).setType("application/json")
                        .putExtra(Intent.EXTRA_TITLE, "RallyCut-plan.json"), code);
            } catch (Exception e) {
                latch.countDown();
            }
        });
        if (!latch.await(10, TimeUnit.MINUTES)) throw new InterruptedException("保存计划取消");
        if (target.get() == null) return;
        try (OutputStream out = activity.getContentResolver().openOutputStream(target.get(), "wt")) {
            if (out == null) throw new IOException("无法写入计划文件");
            out.write(bytes);
        }
    }

    // --------------------------------------------------------------- model

    JSONObject importModelWeights() throws Exception {
        Uri uri = pick("*/*", "导入 RallyBall-S1617.onnx");
        if (uri == null) return setupState();
        File part = new File(activity.getFilesDir(), "import.part");
        try (InputStream in = activity.getContentResolver().openInputStream(uri)) {
            if (in == null) throw new IOException("无法读取模型文件");
            ModelStore.copy(in, part, 0, bytes -> {
                if (cancelled) throw new InterruptedException();
            });
        }
        ModelStore.publish(part, model, runtime, bytes -> {
        });
        return setupState();
    }

    // --------------------------------------------------------------- misc

    String copyAgentBrief() throws Exception {
        if (project == null) throw new IOException("请先导入或打开项目");
        StringBuilder text = new StringBuilder();
        text.append("# RallyCut 项目概况\n\n")
                .append("- 项目文件：").append(projectPath).append('\n')
                .append("- 名称：").append(project.optString("name")).append('\n')
                .append("- 模型：").append(project.optString("model")).append('\n')
                .append("- 原片：").append(project.optJSONObject("video") == null ? "" : project.optJSONObject("video").optString("path"))
                .append('\n')
                .append("- 回合数：").append(project.optJSONArray("rallies") == null ? 0 : project.optJSONArray("rallies").length())
                .append("\n\n安装 RallyCut skill 后读取项目文件，使用 plan / export 命令继续。\n");
        ClipboardManager clip = (ClipboardManager) activity.getSystemService(Context.CLIPBOARD_SERVICE);
        if (clip != null) clip.setPrimaryClip(ClipData.newPlainText("RallyCut 项目概况", text.toString()));
        return text.toString();
    }

    void revealExport() throws Exception {
        Intent intent = new Intent(Intent.ACTION_VIEW)
                .setType("video/mp4")
                .setData(MediaStore.Video.Media.EXTERNAL_CONTENT_URI);
        activity.startActivity(Intent.createChooser(intent, "查看导出视频"));
    }

    private static JSONArray jsonArray(double[] values) throws JSONException {
        JSONArray out = new JSONArray();
        for (double v : values) out.put(v);
        return out;
    }
}
