# RallyCut Android Engine（arm64-v8a）

`bash scripts/build-mobile.sh android` 从仓库根目录构建 `build/mobile/android/rallycut.aar`。使用 JDK 17+、Android SDK 35、NDK 27.3.13750724、Rust `aarch64-linux-android`。构建与设备分析不运行 Python、Go 或 Node。最低 API 24。

将 AAR 放入应用 `libs/`，在 Gradle Kotlin DSL 中添加 `implementation(files("libs/rallycut.aar"))`。应用另行提供可信的 ARM64 ONNX Runtime（模拟器验证 1.22.0）和`RallyBall-S1617.onnx`。两者必须是实际存在的绝对路径，不能使用 APK 内的虚拟路径。若使用 Gradle 的 `jniLibs`，确保 `packaging.jniLibs.useLegacyPackaging = true` 使运行库解压至 `applicationInfo.nativeLibraryDir`。模型不随 AAR 分发，SDK 不联网。不得从任意外部 URI 加载动态库。

```kotlin
// 在后台执行；fd 由调用方持有，指向完整的可定位本地视频。
LocalVideo(runtime.absolutePath, model.absolutePath).use { engine ->
    val result = engine.analyze(fd) { ptsUs, durationUs ->
        reportProgress(ptsUs, durationUs)
    }
    val analysis = JSONObject(result.toString(Charsets.UTF_8))
    // plan 的 duration 为秒，rallies 使用所选回合。
    val request = JSONObject().put("duration", durationSeconds)
        .put("rallies", analysis.getJSONArray("rallies"))
    val segments = LocalVideo.plan(request.toString().toByteArray())
}
```

一次实例只分析一条视频。进度回调运行在分析线程，按视频时间约 250 ms 节流，不代表已经完成。其他线程调用 `cancel()` 可在当前帧处理后中断，抛出 `InterruptedException`，不返回部分结果。`close()` 释放资源；不要在回调内关闭。`plan` 只生成剪辑计划，不编码视频。

当前支持无旋转、固定分辨率、宽为 128 倍数且高为 72 倍数的 YUV420 视频，色彩可为 BT.601 / 709 / 2020、有限或全范围，8 位或 P010。缺少色彩标记时按高度 ≥720 取 BT.709，否则 BT.601。HDR（HLG / PQ）只做矩阵转换，不做色调映射。MediaCodec 由系统选取，未保证硬解；推理为 ORT CPU；先用 MediaCodec 提取首条可选音轨，按 PCM16 时间戳送入共享 Rust 冲击检测，结果 `audio_impacts` 为音频冲击数，不等于击球数。无音轨或解码失败时仅使用视觉证据，不输出此字段。仅分析本地文件，不请求网络权限。

## 0.8.0 共用桌面前端

正式安卓 APK 与桌面版共用 `frontend/src` 一套 React / TypeScript 界面，由 `engine/android/trial/MainActivity.java` 的 WebView 承载：

- `Bridge.java` 注入与 Wails 等价的 `window.go.backend.App` 和 `window.runtime.EventsOn`，返回 JSON 字符串供前端解析；`RallyCutHost.java` 实现项目状态、时间轴编辑、文件选择与任务调度，分析与剪辑计划仍调用共享 Rust `LocalVideo`，相册导出仍调用 `MovieExport`。
- `LocalAssets.java` 通过 `shouldInterceptRequest` 从 APK assets 提供前端，不创建本地 socket；正式 APK 不需要 `INTERNET` 权限。工作台页面是 `file:///rallycut.local/index.html`，由拦截器注入 JS bridge。预览直接播放应用私有目录里的 `file://` 副本，由系统媒体栈 seek；私有视频请求不拦截。`/media/source` 仅作回退：忽略 `Range`、返回带 `Content-Length` 的整段 200。拦截的 206 无法被 Chromium 媒体管线 seek；部分真机即使改成整段 200 仍会 `PIPELINE_ERROR_READ`。
- 窄屏布局在 `frontend/src/mobile.css` 中适配，配色与组件和桌面一致；分析中显示扫描动画与进度，不绘制零散的实时轨迹，完成后再显示完整轨迹。
- `scripts/build-android-trial.sh` 会先执行 `npm --prefix frontend run build` 再把 `frontend/dist` 拷入 `assets/frontend`。

## 正式安卓 APK（内置 RallyBall S1617）

所有安卓版本只发布一个包，模型内置，不提供在线下载模型的 APK。

```sh
../rallyball/.venv/bin/python scripts/export_rallyball_onnx.py   # 仅首次或模型更新时
bash scripts/prepare-android-release.sh
```

输出 `build/release/RallyCut-<版本>-android-arm64.apk`。模型按 `models/rallyball-onnx.json` 的大小和 SHA-256 核对后内置；更新模型时同步清单和 `ModelStore.SIZE`。APK 无 `INTERNET` 权限，首次启动自动准备模型。签名相同，可覆盖安装旧试用版，旧版留在应用私有目录的 BlurBall 模型会被删除。

JNI 加载时开启 `RALLYCUT_HOTSPOTS` 和 `RALLYCUT_TABLE`，与桌面版使用相同的候选过滤。安卓端没有桌面版“前 8 分钟抽帧找球桌”的步骤，只用分析过程中识别到的球桌；没有识别到时不做球桌过滤。

## 0.6.0 相册导出

试用 APK 额外使用 Gradle 8.13（`GRADLE` 可指定可执行路径）、AGP 8.9.2 和 AndroidX Media3 Transformer 1.6.1，首次构建需获取 Maven 依赖。AAR 不依赖 Media3。Android 10+ 分析后点击勾选回合，长按回看，点导出设置前后缓冲。默认将 Rust 计划的各时间段拼接为 H.264 MP4，有音轨时保留 AAC 音频，勾选仅 JSON 可跳过转码。旧系统仅提供计划。编码器由系统和 Media3 选择，不保证硬件加速。

导出期间保持应用前台。使用缓存文件和 MediaStore 待发布项，需预留约两份成片空间。校验时长和音视频轨道后保存到 `Movies/RallyCut`，不会修改原片。独立模拟器上运行 `ANDROID_SERIAL=emulator-5580 bash scripts/test-android-export.sh` 测试取消、多段输出和完整解码，会安装试用版并在模拟器相册留下测试成片。

## 推理后端

默认 `LocalVideo(runtime, model)` 使用 ORT CPU。Android 10 及以上可以显式构造 `LocalVideo(runtime, model, LocalVideo.Backend.NNAPI_STRICT)` 进行硬件试验。该路径关闭 NNAPI CPU 设备、ORT CPU 回退和 FP16 放宽，模型无法完整分配时抛出 IOException。若要改用 CPU，请关闭当前会话，从头重新分析，不能把 CPU 结果标为硬件加速。模拟器的示例驱动不等同于手机 GPU/NPU。

## 模拟器测试

使用独立的本机 ARM64 模拟器。以下命令从构建好的 AAR 提取 JNI 和类，使用 D8 与 `app_process` 运行，测试后清理模拟器临时目录。不安装应用、不使用用户视频。

```sh
ANDROID_SERIAL=emulator-5580 RALLYCUT_ANDROID_ORT=/absolute/libonnxruntime.so \
  RALLYCUT_ONNX_MODEL=/absolute/RallyBall-S1617.onnx bash scripts/test-android.sh
```

加 `RALLYCUT_FULL_DEMO=1` 可用公开 demo 原始整片（不转码）；`RALLYCUT_BACKEND=NNAPI_STRICT` 显式请求严格模式，初始化不可用时测试退出码 3，不计成绩。

测试依赖 SDK Build Tools 35.0.0、adb、FFmpeg，使用公开 demo 的前三秒。不是 Gradle 集成、硬解、真机性能或全量准确率验收。
