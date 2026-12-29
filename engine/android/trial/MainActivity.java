package org.rallycut.trial;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.ClipData;
import android.content.Intent;
import android.graphics.drawable.GradientDrawable;
import android.net.Uri;
import android.os.Bundle;
import android.view.Gravity;
import android.view.View;
import android.view.WindowManager;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.*;
import java.io.*;
import java.net.URL;
import java.util.*;
import java.util.concurrent.*;
import org.rallycut.engine.LocalVideo;

/** Hosts the shared React workbench in a WebView with the local Rust engine. */
public final class MainActivity extends Activity {
    private static final int BG = 0xff111417, MINT = 0xffc2ec94;
    private final ExecutorService jobs = Executors.newSingleThreadExecutor(r -> {
        Thread t = new Thread(r, "RallyCut-model");
        t.setDaemon(true);
        return t;
    });
    private volatile boolean cancelled;
    private volatile RallyCutHost host;
    private volatile Bridge bridge;
    private volatile LocalAssets assets;
    private WebView web;
    private LinearLayout loading;
    private TextView status;
    private ProgressBar progress;
    private int dp(int v) { return Math.round(v * getResources().getDisplayMetrics().density); }

    private String runtime() { return getApplicationInfo().nativeLibraryDir + "/libonnxruntime.so"; }

    @Override
    public void onCreate(Bundle state) {
        super.onCreate(state);
        getWindow().setStatusBarColor(BG);
        getWindow().setNavigationBarColor(BG);
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        loading = new LinearLayout(this);
        loading.setOrientation(LinearLayout.VERTICAL);
        loading.setBackgroundColor(BG);
        loading.setGravity(Gravity.CENTER);
        loading.setPadding(dp(28), dp(28), dp(28), dp(28));
        TextView title = new TextView(this);
        title.setText("RallyCut");
        title.setTextSize(26);
        title.setTextColor(MINT);
        title.setGravity(Gravity.CENTER);
        status = new TextView(this);
        status.setText("正在检查本机模型…");
        status.setTextSize(13);
        status.setTextColor(0xffd7e6d3);
        status.setGravity(Gravity.CENTER);
        status.setPadding(0, dp(12), 0, dp(16));
        progress = new ProgressBar(this, null, android.R.attr.progressBarStyleHorizontal);
        progress.setMax(1000);
        loading.addView(title, -1, -2);
        loading.addView(status, -1, -2);
        loading.addView(progress, dp(220), dp(20));
        setContentView(loading);

        host = new RallyCutHost(this, (name, payload) -> {
            Bridge active = bridge;
            if (active != null) active.emit(name, payload);
        });
        jobs.execute(() -> {
            try {
                if (host.modelReady()) {
                    runOnUiThread(this::openWorkbench);
                    return;
                }
                if (ModelSource.EMBEDDED) {
                    install(null, null, false);
                    runOnUiThread(this::openWorkbench);
                    return;
                }
                runOnUiThread(this::promptModel);
            } catch (Exception | LinkageError error) {
                runOnUiThread(() -> status.setText("模型准备失败：" + error.getMessage()));
            }
        });
    }

    private void promptModel() {
        if (isDestroyed()) return;
        LinearLayout box = new LinearLayout(this);
        box.setOrientation(LinearLayout.VERTICAL);
        TextView info = new TextView(this);
        info.setText("RallyBall S1617 · 本机分析 · 视频不上传\n可通过 HTTPS 下载或导入本地 .onnx 模型。");
        info.setTextColor(0xffd7e6d3);
        info.setTextSize(13);
        info.setPadding(0, dp(8), 0, dp(12));
        box.addView(info);
        new AlertDialog.Builder(this)
                .setTitle("准备识别模型")
                .setView(box)
                .setCancelable(false)
                .setPositiveButton("从 HTTPS 下载", (d, w) -> promptDownload())
                .setNeutralButton("导入本地模型", (d, w) -> pickLocalModel())
                .setNegativeButton("退出", (d, w) -> finish())
                .show();
    }

    private void pickLocalModel() {
        int code = host.nextPick(new RallyCutHost.Picker() {
            public void picked(Uri[] uris) {
                busy(true);
                jobs.execute(() -> {
                    try {
                        install(uris[0], null, false);
                        runOnUiThread(MainActivity.this::openWorkbench);
                    } catch (Exception e) {
                        runOnUiThread(() -> {
                            status.setText("模型校验失败：" + e.getMessage());
                            promptModel();
                        });
                    } finally {
                        runOnUiThread(() -> busy(false));
                    }
                });
            }
            public void cancelled() { promptModel(); }
        });
        startActivityForResult(new Intent(Intent.ACTION_OPEN_DOCUMENT)
                .addCategory(Intent.CATEGORY_OPENABLE).setType("*/*"), code);
    }

    private void promptDownload() {
        EditText input = new EditText(this);
        input.setSingleLine();
        input.setHint("https://…/RallyBall-S1617.onnx");
        input.setText(ModelSource.URL);
        CheckBox mirror = new CheckBox(this);
        mirror.setText("公开模型优先使用 hf-mirror.com，失败后回到 Hugging Face");
        mirror.setChecked(!ModelSource.URL.isEmpty());
        LinearLayout options = new LinearLayout(this);
        options.setOrientation(LinearLayout.VERTICAL);
        options.addView(input);
        options.addView(mirror);
        new AlertDialog.Builder(this).setTitle("下载模型 · 1.0 MiB")
                .setMessage("镜像仅收到公开的固定版本模型路径。视频不会上传。")
                .setView(options).setCancelable(false)
                .setNegativeButton("返回", (d, i) -> promptModel())
                .setPositiveButton("开始下载", (d, i) -> {
                    try {
                        URL url = ModelStore.checked(input.getText().toString().trim());
                        boolean useMirror = mirror.isChecked();
                        ModelStore.sources(url, useMirror);
                        cancelled = false;
                        busy(true);
                        progress.setProgress(0);
                        jobs.execute(() -> {
                            try {
                                install(null, url, useMirror);
                                runOnUiThread(this::openWorkbench);
                            } catch (Exception e) {
                                runOnUiThread(() -> {
                                    status.setText(cancelled ? "已取消" : "下载未完成：" + e.getMessage());
                                    promptModel();
                                });
                            } finally {
                                runOnUiThread(() -> busy(false));
                            }
                        });
                    } catch (IOException e) {
                        status.setText("请输入有效的 HTTPS 模型直链");
                        promptModel();
                    }
                }).show();
    }

    private void busy(boolean running) {
        progress.setProgress(running ? Math.min(990, progress.getProgress()) : 0);
    }

    private void install(Uri uri, URL url, boolean mirror) throws Exception {
        File target = new File(getFilesDir(), ModelSource.FILE);
        File part = new File(getFilesDir(), url == null ? "import.part" : "rallyball-b899bffd.part");
        ModelStore.Listener listener = bytes -> {
            if (cancelled || Thread.currentThread().isInterrupted()) throw new InterruptedException();
            runOnUiThread(() -> {
                progress.setProgress((int) Math.min(990, bytes * 1000L / ModelStore.SIZE));
                status.setText(bytes == ModelStore.SIZE ? "正在校验模型并测试推理…"
                        : (url == null ? "导入" : "下载") + "  " + bytes / 1024 + " / " + ModelStore.SIZE / 1024 + " KiB");
            });
        };
        try {
            if (url != null) new ModelStore().download(url, mirror, part, listener);
            else try (InputStream in = uri == null
                    ? getAssets().open("models/" + ModelSource.FILE)
                    : getContentResolver().openInputStream(uri)) {
                if (in == null) throw new IOException("无法读取模型文件");
                ModelStore.copy(in, part, 0, listener);
            }
            ModelStore.publish(part, target, runtime(), listener);
            runOnUiThread(() -> {
                progress.setProgress(1000);
                status.setText("模型已就绪");
            });
        } finally {
            if (url == null) part.delete();
        }
    }

    private void openWorkbench() {
        if (isDestroyed() || web != null) return;
        try {
            LocalAssets local = new LocalAssets(this, (projectId, sourceId) -> {
                RallyCutHost h = host;
                return h == null ? null : h.videoFor(projectId, sourceId);
            }, Bridge.bootstrap());
            assets = local;
            WebView view = new WebView(this);
            web = view;
            bridge = new Bridge(view, host);
            view.addJavascriptInterface(bridge, "RallyCutNative");
            WebSettings settings = view.getSettings();
            settings.setJavaScriptEnabled(true);
            settings.setDomStorageEnabled(true);
            // The workbench is loaded from APK assets; preview uses the private
            // copied video as file:// so Chromium can seek without intercepting Range.
            settings.setAllowFileAccess(true);
            settings.setAllowFileAccessFromFileURLs(true);
            settings.setMediaPlaybackRequiresUserGesture(false);
            settings.setUseWideViewPort(true);
            settings.setLoadWithOverviewMode(true);
            view.setWebViewClient(new WebViewClient() {
                @Override
                public boolean shouldOverrideUrlLoading(WebView v, WebResourceRequest request) {
                    Uri u = request.getUrl();
                    if (LocalAssets.isAppUrl(u)) return false;
                    try {
                        startActivity(new Intent(Intent.ACTION_VIEW, u));
                    } catch (Exception ignored) {
                    }
                    return true;
                }

                @Override
                public WebResourceResponse shouldInterceptRequest(WebView v, WebResourceRequest request) {
                    Uri uri = request.getUrl();
                    if (LocalAssets.isPrivateMedia(uri, getFilesDir())) return null;
                    LocalAssets current = assets;
                    return current == null ? null : current.handle(uri, request.getRequestHeaders(), request.getMethod());
                }
            });
            view.setWebChromeClient(new WebChromeClient());
            setContentView(view);
            view.loadUrl(LocalAssets.PAGE);
        } catch (Exception e) {
            status.setText("界面启动失败：" + e.getMessage());
            setContentView(loading);
        }
    }

    @Override
    protected void onActivityResult(int request, int result, Intent intent) {
        super.onActivityResult(request, result, intent);
        Uri[] uris = null;
        if (result == RESULT_OK && intent != null) {
            ClipData clip = intent.getClipData();
            if (clip != null && clip.getItemCount() > 0) {
                uris = new Uri[clip.getItemCount()];
                for (int i = 0; i < uris.length; i++) uris[i] = clip.getItemAt(i).getUri();
            } else if (intent.getData() != null) {
                uris = new Uri[]{intent.getData()};
            }
        }
        RallyCutHost h = host;
        if (h != null) h.finishPick(request, uris);
    }

    @Override
    public void onBackPressed() {
        if (web != null && web.canGoBack()) web.goBack();
        else moveTaskToBack(true);
    }

    @Override
    public void onDestroy() {
        cancelled = true;
        RallyCutHost h = host;
        if (h != null) h.close();
        assets = null;
        if (web != null) web.destroy();
        jobs.shutdownNow();
        super.onDestroy();
    }
}
