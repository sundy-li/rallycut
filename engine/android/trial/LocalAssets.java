package org.rallycut.trial;

import android.content.Context;
import android.net.Uri;
import android.webkit.WebResourceResponse;
import java.io.*;
import java.net.URLDecoder;
import java.nio.charset.StandardCharsets;
import java.util.*;
import org.json.JSONObject;

/**
 * Serves the shared React frontend and local video bytes directly to WebView
 * without any network socket, so the offline APK needs no INTERNET permission.
 */
final class LocalAssets {
    static final String ORIGIN = "http://rallycut.local/";
    // Not a real asset path, so WebView must ask shouldInterceptRequest and we can
    // inject the desktop-compatible JS bridge before any module runs.
    static final String PAGE = "file:///rallycut.local/index.html";

    static boolean isAppUrl(Uri uri) {
        if (uri == null) return false;
        String scheme = uri.getScheme();
        if ("file".equals(scheme)) {
            String path = uri.getPath();
            return path != null && (path.startsWith("/android_asset/") || path.startsWith("/assets/")
                    || path.equals("/index.html") || path.equals("/media/source") || path.startsWith("/media/")
                    || "rallycut.local".equals(uri.getHost()));
        }
        return ORIGIN.startsWith("http://" + uri.getAuthority() + "/");
    }

    static boolean isPrivateMedia(Uri uri, File filesDir) {
        if (uri == null || filesDir == null || !"file".equals(uri.getScheme())) return false;
        String path = uri.getPath();
        if (path == null || path.isEmpty()) return false;
        try {
            File file = new File(path).getCanonicalFile();
            File root = filesDir.getCanonicalFile();
            String prefix = root.getPath() + File.separator;
            return file.getPath().startsWith(prefix) && file.isFile();
        } catch (IOException e) {
            return false;
        }
    }

    interface MediaResolver {
        File resolve(String projectId, String sourceId);
    }

    private final Context context;
    private final MediaResolver resolver;
    private final String bootstrap;

    LocalAssets(Context context, MediaResolver resolver, String bootstrap) {
        this.context = context;
        this.resolver = resolver;
        this.bootstrap = bootstrap;
    }

    WebResourceResponse handle(Uri uri, Map<String, String> headers) {
        return handle(uri, headers, "GET");
    }

    WebResourceResponse handle(Uri uri, Map<String, String> headers, String method) {
        try {
            String path = uri.getPath();
            if (path == null) path = "/";
            path = URLDecoder.decode(path, "UTF-8");
            if (path.startsWith("/android_asset/frontend"))
                path = path.substring("/android_asset/frontend".length());
            if (path.startsWith("/rallycut.local"))
                path = path.substring("/rallycut.local".length());
            if (path.isEmpty()) path = "/";
            if (path.equals("/media/source")) return media(uri.getQuery(), range(headers), method);
            return asset(path);
        } catch (Exception e) {
            android.util.Log.w("RallyCut", "Asset request failed: " + uri, e);
            return response("text/plain", 500, "Request failed", Collections.emptyMap(),
                    new ByteArrayInputStream("Request failed".getBytes(StandardCharsets.UTF_8)));
        }
    }

    private WebResourceResponse asset(String path) throws IOException {
        String clean = path.replace('\\', '/');
        if (!clean.startsWith("/")) clean = "/" + clean;
        if (clean.contains("..")) clean = "/index.html";
        if (clean.equals("/")) clean = "/index.html";
        InputStream in;
        try {
            in = context.getAssets().open("frontend" + clean);
        } catch (IOException missing) {
            if (clean.contains(".")) return notFound();
            in = context.getAssets().open("frontend/index.html");
        }
        byte[] bytes = readAll(in);
        in.close();
        String type = contentType(clean);
        if (clean.equals("/index.html")) {
            String html = indexWithBootstrap(new String(bytes, StandardCharsets.UTF_8));
            html = html.replace("src=\"/assets/", "src=\"./assets/")
                    .replace("href=\"/assets/", "href=\"./assets/")
                    .replace(" crossorigin", "");
            bytes = html.getBytes(StandardCharsets.UTF_8);
        }
        Map<String, String> head = new HashMap<>();
        head.put("Cache-Control", "no-store");
        return response(type, 200, "OK", head, new ByteArrayInputStream(bytes));
    }

    private WebResourceResponse media(String query, String range, String method) throws IOException {
        Map<String, String> params = new HashMap<>();
        if (query != null) for (String pair : query.split("&")) {
            int eq = pair.indexOf('=');
            if (eq > 0) params.put(URLDecoder.decode(pair.substring(0, eq), "UTF-8"),
                    URLDecoder.decode(pair.substring(eq + 1), "UTF-8"));
        }
        File file = resolver.resolve(params.get("project"), params.get("v"));
        if (file == null || !file.isFile()) {
            android.util.Log.w("RallyCutMedia", "missing file project=" + params.get("project")
                    + " v=" + params.get("v") + " range=" + range);
            return notFound();
        }
        final long size = file.length();
        Map<String, String> head = new HashMap<>();
        head.put("Cache-Control", "no-store");
        head.put("Accept-Ranges", "none");
        head.put("Content-Length", Long.toString(size));
        android.util.Log.d("RallyCutMedia", "serve " + file.getName() + " " + size
                + " bytes; method=" + method + " requested range=" + range);
        if ("HEAD".equalsIgnoreCase(method)) {
            return response(contentType(file.getName()), 200, "OK", head,
                    new ByteArrayInputStream(new byte[0]));
        }
        // Fallback if a caller still hits /media/source: ignore Range and return
        // the whole file. Android preview prefers a native file:// URL instead,
        // because intercepted streams are not reliably seekable on every WebView.
        InputStream stream = new FilterInputStream(new FileInputStream(file)) {
            private long remaining = size;
            @Override
            public int read(byte[] b, int off, int len) throws IOException {
                if (remaining <= 0) return -1;
                int n = super.read(b, off, (int) Math.min(len, remaining));
                if (n > 0) remaining -= n;
                return n;
            }
            @Override
            public int read() throws IOException {
                byte[] one = new byte[1];
                return read(one, 0, 1) < 0 ? -1 : one[0] & 0xff;
            }
        };
        return response(contentType(file.getName()), 200, "OK", head, stream);
    }

    private static WebResourceResponse notFound() {
        return response("text/plain", 404, "Not Found", Collections.emptyMap(),
                new ByteArrayInputStream("Not found".getBytes(StandardCharsets.UTF_8)));
    }

    private static WebResourceResponse response(String type, int status, String reason,
            Map<String, String> headers, InputStream stream) {
        String mime = type.split(";")[0].trim();
        String charset = type.contains("charset=") ? "utf-8" : null;
        Map<String, String> all = new HashMap<>(headers);
        all.put("Content-Type", type);
        return new WebResourceResponse(mime, charset, status, reason, all, stream);
    }

    private static String range(Map<String, String> headers) {
        if (headers == null) return null;
        for (Map.Entry<String, String> entry : headers.entrySet()) {
            if ("Range".equalsIgnoreCase(entry.getKey())) return entry.getValue();
        }
        return null;
    }

    private String indexWithBootstrap(String html) {
        String script = "<script>" + bootstrap + "</script>";
        int head = html.indexOf("</head>");
        if (head >= 0) return html.substring(0, head) + script + html.substring(head);
        return script + html;
    }

    private static byte[] readAll(InputStream in) throws IOException {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        byte[] buffer = new byte[16384];
        for (int n; (n = in.read(buffer)) != -1; ) out.write(buffer, 0, n);
        return out.toByteArray();
    }

    private static String contentType(String name) {
        String lower = name.toLowerCase(Locale.ROOT);
        if (lower.endsWith(".html")) return "text/html; charset=utf-8";
        if (lower.endsWith(".js") || lower.endsWith(".mjs")) return "text/javascript; charset=utf-8";
        if (lower.endsWith(".css")) return "text/css; charset=utf-8";
        if (lower.endsWith(".json")) return "application/json; charset=utf-8";
        if (lower.endsWith(".svg")) return "image/svg+xml";
        if (lower.endsWith(".png")) return "image/png";
        if (lower.endsWith(".ico")) return "image/x-icon";
        if (lower.endsWith(".woff2")) return "font/woff2";
        if (lower.endsWith(".mp4")) return "video/mp4";
        if (lower.endsWith(".mov")) return "video/quicktime";
        if (lower.endsWith(".webm")) return "video/webm";
        if (lower.endsWith(".mkv")) return "video/x-matroska";
        return "application/octet-stream";
    }
}
