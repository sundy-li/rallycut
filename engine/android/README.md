# RallyCut Android Engine（arm64-v8a）

`bash scripts/build-mobile.sh android` 从仓库根目录构建 `build/mobile/android/rallycut.aar`。使用 JDK 17+、Android SDK 35、NDK 27.3.13750724、Rust `aarch64-linux-android`。构建与设备分析不运行 Python、Go 或 Node。最低 API 24。

将 AAR 放入应用 `libs/`，在 Gradle Kotlin DSL 中添加 `implementation(files("libs/rallycut.aar"))`。应用另行提供可信的 ARM64 ONNX Runtime（模拟器验证 1.22.0）和已验证的 BlurBall ONNX 文件。两者必须是实际存在的绝对路径，不能使用 APK 内的虚拟路径。若使用 Gradle 的 `jniLibs`，确保 `packaging.jniLibs.useLegacyPackaging = true` 使运行库解压至 `applicationInfo.nativeLibraryDir`。模型不随 AAR 分发，SDK 不联网。不得从任意外部 URI 加载动态库。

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

当前支持无旋转、固定分辨率、宽为 128 倍数且高为 72 倍数的有限范围 BT.601/709 YUV420 视频。MediaCodec 由系统选取，未保证硬解；推理为 ORT CPU；先用 MediaCodec 提取首条可选音轨，按 PCM16 时间戳送入共享 Rust 冲击检测，结果 `audio_impacts` 为音频冲击数，不等于击球数。无音轨或解码失败时仅使用视觉证据，不输出此字段。仅分析本地文件，不请求网络权限。

## 试用 APK 的模型准备

AAR 不请求网络权限。0.3.0 试用 APK 单独声明 INTERNET，只在用户确认下载后请求其提供的 HTTPS 直链及 HTTPS 重定向。未配置默认 ONNX 下载源，不使用原始 PyTorch 权重链接。仅支持配套模型，下载与导入均调用 `LocalVideo.verifyModel` 做固定哈希及前向自检。取消后可重新输入链接续传；不要将私有链接提交到仓库。已有模型启动时本地检查，无联网请求。

0.4.0 增加可选 `hf-mirror.com` 镜像。仅为已获授权的公开 ONNX 仓库设置构建变量 `RALLYCUT_HF_REPO=owner/repo` 和 `RALLYCUT_HF_REVISION`（完整 40 位提交 ID），根目录文件名 `BlurBall.onnx`，再运行 `bash scripts/build-android-trial.sh`。未配置时不预填地址。勾选镜像后先请求同路径的镜像，传输或哈希失败则回到 `huggingface.co`。私有仓库不要勾选；带查询参数的地址、其他主机及 `main` 不可用于镜像。不会自动上传或创建仓库。

## 0.6.0 相册导出

试用 APK 额外使用 Gradle 8.13（`GRADLE` 可指定可执行路径）、AGP 8.9.2 和 AndroidX Media3 Transformer 1.6.1，首次构建需获取 Maven 依赖。AAR 不依赖 Media3。Android 10+ 分析后点击勾选回合，长按回看，点导出设置前后缓冲。默认将 Rust 计划的各时间段拼接为 H.264 MP4，有音轨时保留 AAC 音频，勾选仅 JSON 可跳过转码。旧系统仅提供计划。编码器由系统和 Media3 选择，不保证硬件加速。

导出期间保持应用前台。使用缓存文件和 MediaStore 待发布项，需预留约两份成片空间。校验时长和音视频轨道后保存到 `Movies/RallyCut`，不会修改原片。独立模拟器上运行 `ANDROID_SERIAL=emulator-5580 bash scripts/test-android-export.sh` 测试取消、多段输出和完整解码，会安装试用版并在模拟器相册留下测试成片。

## OPPO Vulkan 本地实验（不发布）

先 `bash scripts/build-mobile.sh android`。在 `build/mobile/bench` 解压 Tencent/ncnn 20261020 的 `ncnn-20261020-android-vulkan-shared.zip`，放置该 tag 的 `LICENSE.txt` 为 `ncnn-LICENSE.txt`；复制已校验的本地 BlurBall.onnx 为 `model.onnx`，以 pnnx 20261020 执行 `pnnx model.onnx 'inputshape=[1,9,288,512]' fp16=0`。参数文件与权重仅本地使用。设置 `ANDROID_SERIAL` 和 `RALLYCUT_USB_SERIAL` 为同一授权 USB 设备序列号，回仓库根运行 `bash scripts/test-android-vulkan.sh` 安装三轮前台基准，或加 `--trial` 安装独立 GPU 试用包并推送外置模型。此包的 JNI 在链接时替换预测回调，仅用于受控设备，不能作为通用 AAR。未通过全部精度验收。见 `docs/throughput.md` 第 50 项。

## 推理后端

默认 `LocalVideo(runtime, model)` 使用 ORT CPU。Android 10 及以上可以显式构造 `LocalVideo(runtime, model, LocalVideo.Backend.NNAPI_STRICT)` 进行硬件试验。该路径关闭 NNAPI CPU 设备、ORT CPU 回退和 FP16 放宽，模型无法完整分配时抛出 IOException。若要改用 CPU，请关闭当前会话，从头重新分析，不能把 CPU 结果标为硬件加速。模拟器的示例驱动不等同于手机 GPU/NPU。

## 模拟器测试

使用独立的本机 ARM64 模拟器。以下命令从构建好的 AAR 提取 JNI 和类，使用 D8 与 `app_process` 运行，测试后清理模拟器临时目录。不安装应用、不使用用户视频。

```sh
ANDROID_SERIAL=emulator-5580 RALLYCUT_ANDROID_ORT=/absolute/libonnxruntime.so \
  RALLYCUT_ONNX_MODEL=/absolute/BlurBall.onnx bash scripts/test-android.sh
```

加 `RALLYCUT_FULL_DEMO=1` 可用公开 demo 原始整片（不转码）；`RALLYCUT_BACKEND=NNAPI_STRICT` 显式请求严格模式，初始化不可用时测试退出码 3，不计成绩。

测试依赖 SDK Build Tools 35.0.0、adb、FFmpeg，使用公开 demo 的前三秒。不是 Gradle 集成、硬解、真机性能或全量准确率验收。
