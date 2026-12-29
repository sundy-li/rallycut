# Windows 内置运行环境：Rust + DirectML

Windows x64 只发布一个 NSIS 安装包 `RallyCut-<version>-windows-amd64-setup.exe`。旧的免安装 EXE、`RallyCut-runtime-windows-amd64.zip` 和对外发布的 `runtime-bundle.json` 已取消。

## 安装目录

NSIS 先展开运行环境，再复制 `RallyCut.exe`。`RallyCut.exe` 内嵌本版 ID（`backend/runtimeenv/bundled-id.txt`）和清单哈希（`backend/setup/runtime-bundle.json`），只读取自身旁边的：

```text
runtimes/windows-x64-<version>/
  bundle-manifest.json            全部文件的大小与 SHA-256
  bin/ffmpeg.exe, ffprobe.exe     音轨、探测与导出
  engine/rallycut-engine.exe      Rust 分析引擎（--features ort）
  engine/av*.dll, swscale-*.dll   LGPL FFmpeg 解码库及对应源码
  engine/onnxruntime*.dll         ONNX Runtime 1.22.0 DirectML
  engine/DirectML.dll             DirectML 1.15.4
  engine/vcruntime140*.dll, msvcp140*.dll …  Visual Studio redist 目录的 app-local CRT
  models/RallyBall-S1617.onnx     与安卓相同的固定 ONNX 模型
  notices/                        来源与许可
```

运行环境不再包含 Python、PyTorch、OpenCV 或 NumPy。

## 分析路径

- `backend/analysis/onnx.go` 固定 ONNX 模型、`onnxruntime.dll` 与 `DirectML.dll` 的大小和 SHA-256；`TestONNXPinsMatchManifests` 与 `models/rallyball-onnx.json`、`scripts/windows-onnxruntime.json` 对账。
- Go 每次启动引擎都设置 `RC_BENCH_PACKAGE` 和 `RALLYCUT_ORT_LIBRARY`，丢弃继承来的同名变量。系统目录里可能存在其他版本的 `onnxruntime.dll` 和 `DirectML.dll`，不能按名称搜索加载。引擎会先加载安装目录中的 `DirectML.dll`。
- Windows 优先用 DirectML 在 DirectX 12 GPU 上推理；没有可用 GPU、会话创建失败或首次前向失败时，改用同一套 ONNX Runtime 的 CPU。引擎在 stderr 打印 `rallycut-ort-device=directml` 或 `rallycut-ort-device=onnxruntime`。
- ONNX 导出只有 batch=1。`engine/core/src/onnx.rs` 把桌面提交的多窗口批次逐个推理；安卓只提交单窗口。
- 跟踪、回合、声音与可选球桌规则与 macOS、安卓共用 `engine/core`。
- Go 将摘要记录为 `device=directml` 或 `device=onnxruntime`、`precision=fp32`、`batch_size=1`、`weights_sha256=<ONNX SHA-256>`；分析缓存键包含模型、`onnxruntime.dll` 和 `DirectML.dll` 的哈希。
- 安装器要求 Windows 10 2004（19041）或更新，并需要 DirectX 12 GPU 才能走 DirectML。
- 不使用 CUDA。DirectML 选择高性能 GPU，避免远程桌面的虚拟显示适配器。
- DirectML 会话在进程退出前不主动销毁：该驱动组合在会话析构时可能以 `0xc0000409` 中止，而推理结果已经写完。引擎进程本身是短生命周期的。

## 启动检查

`backend/setup/windows.go` 按清单校验全部文件，运行内置 FFmpeg／FFprobe，校验模型，再执行一次真实 ONNX 前向。全部通过才 ready。失败时离线报告原因，只允许重新检查或重装，不下载任何内容，也不创建第二套环境。成功后的快速启动见 [startup-ready-cache.md](startup-ready-cache.md)。

## 构建

```bash
# macOS + mingw-w64（交叉编译引擎）
bash scripts/build-native.sh x86_64-pc-windows-gnu
# Windows，带 Visual Studio redist 与 NSIS
VERSION=<version> python scripts/build_windows_runtime.py
VERSION=<version> just package-windows
```

`scripts/build_windows_runtime.py` 从固定地址下载 ONNX Runtime DirectML 包、DirectML 可再发行库、ONNX 模型和 FFmpeg，核对大小与 SHA-256，运行模型自检和短解码，并写入本次构建嵌入的清单。旧版 MinGW（如 GCC 13.2 配套的 mingw-w64）不能正确链接 Rust 1.101 的 Windows 程序，CI 使用 Homebrew 当前版本，Windows 作业上的自检会拦截无法启动的引擎。

## 验证

- Windows CI：静默安装后运行 `TestInstalledRuntimeFirstUse` 和 `TestWindowsUnicodeProjectImportPreviewExport`；后者用安装目录中的引擎分析中文路径下的演示视频。
- 同片 A/B：在 macOS 上用同一份解码对公开演示视频 `rallycut-demo.mp4` 分别跑 Core ML FP16 和 ONNX FP32，879 个评分帧中 289 帧两边都有候选且彼此没有单边缺失，位置差中位数约 3e-7（归一化坐标），28 条轨迹和 3 个候选回合相同。这只说明两种后端在该片段上一致，不是整场准确率。
