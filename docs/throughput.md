# 处理 FPS、预处理优化与 VideoToolbox A/B

> 2026-12-28 起各端统一使用 RallyBall S1617。此前条目如未注明 S1617，均为旧的 BlurBall 模型实测，不代表当前速度。

## 优化日志（新到旧，每项与代码同一提交）

统一微测：M5 Max，默认 demo 前 120 帧，Core ML 子进程，先依次对前 4/1/2/3/6/7 个窗口取热图哈希，再循环 10 批完整输入，每轮 30 批、5 轮取 FPS 中位数。只计 `predict_heatmaps`，不代表整片速度。下方历史回放不适用于新源码，L0 需重建。

以后每项实测记录：基线提交与路径、素材和区间、硬件及参数、计时边界、旧值 → 新值、绝对差和百分比、等价性检查、是否采用。吞吐提升 = 新/旧 − 1；耗时节省 = 1 − 新/旧。无可比历史数据时同轮重测参考路径；不能比较则说明原因，不跨阶段累加收益。`git log --oneline -- docs/throughput.md` 可定位对应实验提交。

### 51 OPPO 1080p 长片 / 音视频并行实验

第 50 项双队列前台基准，用户授权的本地 159.36 秒视频，4,776 帧，USB，计 analyze 不含打开模型。原版 149.965 s（31.85 FPS）。用两个独立只读描述符、独立 Rust 音频句柄，线程结束后移交音频：118.557 / 143.299 / 145.978 s，均值 135.945 s（35.13 FPS），比原单次少 14.02 s（9.35%），完整结果摘要相同（1,666 检测帧、85 轨迹、16 回合）。温控状态 2/2/3 后停止，不同热状态不能归因于单项优化。一次重装后未收集到终态，冷启动三次通过；未作为工作台默认值。40 s 目标未达。

已拒绝：256×144 输入再放大热图 100.494 s 仅 1 回合；每 3 / 5 帧选一帧分别 62.023 / 41.444 s、6 / 0 回合；每四组取一组三连帧 50.863 s、0 回合。解码等待缩短到 0.5 ms 全帧 163.262 s，不采用。没有独立人工真值，计数不是准确率。复测只通过显式 RALLYCUT_MEDIA_ID 和单片只读 URI 授权，不提交素材。

### 50 OPPO PLG110 / Mali-G1-Ultra MC12，Vulkan 实验版

同第 49 项公开 720p demo，USB，879 分析帧、293 个不重叠窗口。ncnn 20261020 FP16，固定 512×288，不跳帧。合成固定输入上 cooperative matrix 热图和 13721.7 vs FP32 94.93，明显异常，禁用。关闭 Winograd、SGEMM。后台串行 Vulkan 56.787 s（15.48 FPS），单在途窗口一轮 29.163 s 但退出时 MediaCodec_loop 发生 FORTIFY，不能作为通过依据；随后显式 stop 和 release。前台独立 ProbeActivity（包含解码、音频、预览和最终结果，不含模型打开）单队列 29.120/31.319/31.678 s，双队列 23.866/24.048/23.951 s；均值 30.706 → 23.955 s（−6.751 s，−22.0%），28.63 → 36.70 FPS（+8.07，+28.2%）。双队列另计打开 1.839/1.932/1.920 s，不含应用启动或初始模型校验。不是长片稳定成绩。两组 GPU JSON 均为 a632a94e…，279 检测帧、29 轨迹、3 回合，CPU 30 轨迹。未验证六片 F1，不替代默认后端。独立 GPU 试用包仅安装启动及初始化，不算完整工作台 UI 验收。

### 49 OPPO PLG110 真机首测（`b0d36ac`，Android 17，MT6993）

USB 连接，`ANDROID_SERIAL` 和 `RALLYCUT_USB_SERIAL` 显式设为同一 USB 设备，使用 `scripts/test-android.sh` 的 AAR / app_process 路径，非前台 UI 性能。CPU 整片公开 demo 879 帧 192.382 s（4.57 FPS），279 检测帧、30 轨迹、3 回合、38 冲击；数量同模拟器但 JSON 哈希不同。640×360 三秒短片 87 帧 15.262 s（5.70 FPS）。严格 NNAPI 初始化退出 3，原因未定位。APK 0.6.0 安装启动、Instrumentation 取消后导出成功；同第 48 项两段均从零 PTS 起播，视频 4.033 s、音频 4.133152 s，差 100.152 ms，**未通过** <100 ms 门槛，另行完整解码通过。未测内容同步或长片降频。测试脚本仅回读该次发布的测试成片。

### 48 Android 相册导出（基线 `f768a04`）

Android 35 ARM64 模拟器，0.6.0 签名 APK，公开 demo，Instrumentation 通过 Rust plan 生成 0.5–2、4.5–7 秒两段。启动取消后再次导出成功，MediaStore 成片 H.264 4.033 s、AAC 4.063492 s，轨道时长差 30.492 ms，FFmpeg 完整解码通过。时长差不是内容同步测量。未验收全 UI、真机编码器、长片或空间不足，不计推理性能收益。

### 47 Android 回合筛选及剪辑计划（基线 `0fac480`）

0.5.0 试用版提供多选、长按回看、前后缓冲和 JSON 计划保存。`LocalVideo.plan` 不再依赖打开的模型。Android 35 ARM64 模拟器短片 AAR 测试验证空选择拒绝、单段计划、取消和预览；APK 签名、安装及冷启动通过，尚未人工核验系统保存对话框。不是 MP4 导出，不改变推理速度。

### 46 Android 严格 NNAPI 试验（基线 `89e480c`）

Android 35 ARM64 模拟器，ORT 1.22.0。`RALLYCUT_BACKEND=NNAPI_STRICT` 禁用两层 CPU 回退，ORT 初始化明确报告部分节点分配给 CPU，测试退出 3，无硬件速度成绩，不启用为默认。`RALLYCUT_FULL_DEMO=1` 公开 demo 原片完整 CPU analyze（不含模型打开）单次前后 71.467 → 65.319 s（−6.148，−8.60%），879 分析帧 12.30 → 13.46 FPS（+1.16，+9.41%）。CPU 算法未改，不归因为加速。结果 JSON 哈希相同，279 检测帧、30 轨迹、3 回合、38 音频冲击；不是六片标注成绩或真机硬件验收。

### 45 Android 小模型打包策略（基线 `de3ff52`）

`models/blurball-onnx.json` 统一构建与 Rust 运行时摘要。按 `docs/licenses.md`，仅在体积 ≤ 32,000,000 字节、捆绑许可已确认且有依据时内置，构建时核对原文件及暂存副本。内置分支移除联网权限并从资产准备模型。当前清单为 pending，实际构建输出 external，APK v2/v3 签名通过，assets 仅含 ORT 声明。Core + ORT 24 项测试、严格 Clippy 通过；未在设备测试内置分支。构建策略不计分析性能收益。

### 44 Android Hugging Face 镜像（基线 `a7ccba4`）

0.4.0 支持固定提交预填及可选 `hf-mirror.com` → `huggingface.co` 回退。JVM 模拟传输覆盖摘要错误切源、续传、取消、非公开格式拒绝；APK v2/v3 签名验证通过。未发布派生模型、未配置默认源、未验证真实公网下载。不改变分析路径，不计 FPS 收益。

### 43 Android 试用版模型准备（基线 `16a9ca1`）

0.3.0 试用包允许用户明确确认 HTTPS 直链，保留离线导入。没有预置派生 ONNX 镜像，原始权重不能直接使用。Rust 校验固定长度、SHA-256 和 ORT 前向，再原子安装。Android 35 ARM64 模拟器升级及启动通过，AAR 验证有效模型、无效文件、取消、预览及分析，带音轨结果哈希与第 42 项一致。JVM 模拟响应测试覆盖中断续传、拒绝 HTTP、取消；未验证公网模型下载。只改变准备流程，不计分析 FPS 收益。

### 42 Android 轨迹和回合预览（基线 `a13c21f`）

同第 41 项模拟器、带 AAC 短片及计时范围，单次无预览 → 开启预览 6.438 → 6.384 s（−0.054，−0.84%），13.514 → 13.628 FPS（+0.114，+0.84%），在波动内，不归因为提速。带音轨和无音轨均收到 8 次预览，最终结果哈希各自与第 41 项一致。预览按耗时动态限频，只展示视觉候选，最终结果才融合音频。0.2.0 试用 APK 在 Android 35 模拟器从 0.1.0 覆盖安装并冷启动成功，预览数据验证使用 AAR 测试而非真机界面。

### 41 Android 音频证据（基线 `ea9cf92`）

Android 35 ARM64 模拟器，demo 前 3 秒 640×360，MediaCodec 解码 AAC 后由共享 Rust 按 PTS 混音、面积重采样到 16 kHz、提取 3 个冲击，并用于最终分段。音轨版 analyze 6.438 s（13.51 FPS），无音轨 6.461 s（13.47 FPS），均为 87 分析帧、38 检测帧。无声结果哈希与第 40 项一致。不同输入不计算优化收益；非 FFmpeg 重采样逐点等价证明。无音轨和解码失败时仅视觉。Core 23 项、严格 Clippy 通过。

### 40 Android YUV 直入共享 BGR 缓冲（基线 `1f72c29`）

Android 35 ARM64 模拟器，ORT 1.22 CPU，公开 demo 前 3 秒 640×360 无音频，`scripts/test-android.sh` 的 analyze 调用（不含模型打开）。Java → Rust ABBA 7.434473 / 7.041433 / 7.242248 / 6.854139 s，均值 7.144306 → 7.141840 s（−0.002466 s，−0.035%），87 分析帧 12.178 → 12.182 FPS（+0.004，+0.035%）。差异远小于波动，不宣称加速。四次结果 JSON SHA-256 相同，38 检测帧，取消及计划通过。采用以删除逐像素 Java 循环和每会话 4×宽×高字节 BGRA 中间缓冲，保留有限范围 BT.601/709 整数系数。

### 39 Android 试用 APK（基线 `2ec980c`）

`scripts/build-android-trial.sh` 使用已构建的 AAR、本地 ORT 1.22.0 ARM64 库和对应许可声明构建试用包。模型单独导入并校验 SHA-256。Android 35 ARM64 模拟器签名安装、系统选择器导入模型、选择公开 demo 转码短片（8 秒、640×360）后显示 237 分析帧、2 个回合；未验证真机、回看边界或导出。首次 APK 验收，无可比速度基线，不计 FPS 收益。

### 38 Android SDK AAR 与模拟器（基线 `7b3ccb5`）

`bash scripts/build-mobile.sh android` 打包 ARM64 AAR，不含模型、ORT 或 Python。`scripts/test-android.sh` 在本机 Android 35 ARM64 模拟器从 AAR 提取类和 JNI，用 D8 + app_process 运行 MediaCodec → Rust → ORT CPU 1.22.0。公开 demo 前 3 秒转为 640×360，第一轮在首次进度取消，第二轮得到 87 分析帧、38 检测帧、12 次进度，独立计划请求返回一个片段。首次跑通，未做同口径速度 A/B，不报告 FPS 增益。不是手机实测、Gradle APK 验收或六片回归。接口及限制见 `engine/android/README.md`。

### 37 共享移动帧管线接入几何（基线 `5c88604`）

`surface.rs` 为 Android/iOS 共用 BGRA 管线提供按 PTS 采样、连续两次偏移确认、同镜头平移及切镜清除。无证据继续全帧检测。Core 21 项及严格 Clippy 通过，包括合成桌面多帧确认、移动越界拒绝和切镜清空。未做六片移动端对照，不计速度或 F1 收益。

### 36 球桌候选像素提取（基线 `0c9f59d`）

`engine/core/src/table.rs` 新增纯 Rust HSV、二值边缘、侧视色块和透视白边候选。`scripts/check_net_pixels.py` 使用相同 960×540 输入，六片各前 360 帧每 12 帧取一帧。首版连续半平面掩码 177/180 一致，改为含边缘像素的逐行填充再做 5×5 腐蚀后，候选方法、顺序和矩形 180/180 一致。未比较浮点评分；侧视使用连通像素数而非轮廓面积，不能推断全部场景等价。Core 20 项、严格 Clippy 通过。仅采用共享检测模块，未修改默认分析，不计整片时间、FPS 或 F1 收益。

### 35 侧视球网像素提取（基线 `fc65cbb`）

`engine/core/src/{lines,net}.rs` 从 960×540 BGR 和可信侧视框提取双暗柱。构建 `cargo build -p rallycut-core --example net_probe --release --locked` 后用 `scripts/check_net_pixels.py` 对照：100 组合成柱宽全部一致（76 正例）；0041、0043 各前 360 帧每 12 帧抽样，参考侧视框 30+29 个，全部一致但均无网区，不能证明真实正例。Core 19 项和严格 Clippy 通过。采用为共享模块，框仍由参考检测提供，未切换生产路径，不计整片耗时、FPS 和准确率收益。

### 34 共享桌面与球网投票（基线 `641c3b5`）

`engine/core/src/geometry.rs` 迁移同镜头多时刻聚类、竞争桌面拒绝和球网中位数。`.venv/bin/python scripts/check_geometry_vote.py` 固定种子合成 1000 个候选窗口，与参考逐字段一致（507 接受、493 拒绝）。Core 18 项测试和严格 Clippy 通过。采用为共享模块，尚未接入像素候选提取，不改变桌面默认路径；没有真实视频前后耗时、FPS 或 F1 收益。

### 33 空几何消融（基线 `939133e`，不采用为默认）

`scripts/check_native_rallies.py` 保留参考几何时六片逐字段匹配；加 `--without-geometry` 保留相同原始点、切镜、音频，仅清空几何，TP/FP/FN 244/3/11 → 231/11/24，F1 97.21116% → 92.95775%（−4.25341 个百分点），低于 97.21% 时退出非零。只做 L0 回放，不计新鲜推理时间或 FPS。球检测仍不应依赖球桌，但不能直接删掉提供可选几何的实现。

### 32 Go 直连 Rust（基线 `d30d3e2`）

Apple Silicon 显式 `RALLYCUT_RUNTIME=rust-local`，`RALLYCUT_NATIVE_ENGINE` 指向绝对路径，需已有 `BlurBall.mlpackage` 和校验记录。`RALLYCUT_NATIVE_E2E=1 go test -race ./backend/analysis -run TestNativeEmbeddedWorker -count=1` 使用不存在的 Python 路径和空 worker，通过本地前向、demo 预览、轨迹、两次切镜及取消。测试总计 2.75 s，含自检和第二次取消，不是推理耗时，不换算 FPS 或收益。仅实验采用：桌面几何关闭，没有该路径的六片等价证据，不替换默认安装流程。

### 31 ARM64 移动适配（基线 `6017302`）

`bash scripts/build-mobile.sh` 构建 iOS 18 静态库和 Android Java/JNI 库通过，输出 `build/mobile/`。iOS 使用 Core ML，Android 需另供 ONNX Runtime 动态库；不含模型。采用为开发 SDK。没有连接真机，无同口径前后耗时、FPS 和准确率，不计加速。

### 30b Rust 会话、发球和死球规则（基线 `9b9ded2`）

M5 Max，demo 879 帧，Core ML Worker 同轮 ABBA，Python 参考与原生流各两次取平均：2.599861 → 2.002456 s（−0.597405 s，−22.98%），338.095 → 438.961 FPS（+100.866，+29.83%），30 轨迹、4 回合。比较的是整条路径，不是单独分段的加速。

`scripts/check_native_rallies.py` 六片缓存回放逐字段匹配；`scripts/benchmark_worker.py --verify-library` 六片新鲜混合流也匹配，TP/FP/FN 244/3/11，F1 97.211%。采用共享 Session 输出最终结果。两者均有参考几何，不代表无几何独立模式。新增 `--plan` 和 C ABI 为接口迁移，不替代现有多源导出，不计性能收益。

### 30a 侧视分段与显示过滤（基线 `88ebc4b`）

`bb83056` 将 `ball_runs` 和 side-transit-v4 移入共享库，临时对照程序对 `test_rally_transits` 的 20 次直接 episodes 调用逐字段相等（19 项测试中 2 项跳过）。尚未替换生产回合入口。Core ML 流式路径已接入 Rust `off_play`；只标记，不改变回合输入。六片 `--verify-library` 轨迹、回合等均 matched，244/3/11，F1 97.21% → 97.21%（0 pp）。两次六片新鲜 worker 总耗时 718.182 → 664.979 s（−53.203 s，−7.41%），非交错实验，不归因于显示过滤。iOS/Android ARM64 交叉构建通过，未实机测试。

### 29 共享 Rust 轨迹跟踪与接纳（基线 `6cb93af`）

M5 Max，Core ML `stream` 将不可变镜头编号随 PTS 一起送入推理线程，按帧发出已接纳轨迹，结束时单独排空。Python 仅消费这些轨迹，不重复匹配；portable 和 L0 回放仍用 Python 基准。切镜、失配、静止点过滤有 Rust 测试。`off_play` 显示标记和回合仍在 Python。

`benchmark_worker.py --video site/public/media/rallycut-demo.mp4 --fraction 1` 同轮 ABBA：Python 2.616 → 原生 2.212 s（−0.403 s，−15.41%），336.07 → 397.31 FPS（+61.24，+18.22%），879 帧、30 轨迹、4 回合一致。这是整条路径，不能归因给跟踪器；相对第 28 项原生 2.198 → 2.212 s（+0.014 s，+0.66%，不同轮次），采用为跨端共享，不宣称提速。

`--verify-library` 六片新鲜推理逐片 matched，TP/FP/FN 244/3/11，F1 97.21% → 97.21%（0 pp）。核心已交叉编译 iOS 和 Android ARM64，未验证移动端推理。

### 28 提取共享 `rallycut-core`（基线 `901ff35`）

在 `engine/` 执行 `cargo build --locked --release -p rallycut-core --target aarch64-apple-ios` 得到静态库。Android 设置 `CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER` 为 NDK 的 `aarch64-linux-android24-clang` 路径，改用 `--target aarch64-linux-android` 得到 `.so`。`core/include/rallycut.h` 暴露 BGR24 → RGB CHW 和热图 → 原片归一化点，宿主负责本地解码、时间戳和推理。iOS 通过 C 链接，Android ARM64 仅依赖 libc/libdl；未在手机运行，尚非完整回合分析 ABI。

M5 Max，demo 全 worker 同轮 ABBA Python/原生/原生/Python 2.6553/2.4036/1.9919/2.4822 s，2.569 → 2.198 s（−0.371 s，−14.44%），342.19 → 399.95 FPS（+57.77，+16.88%），879 帧/30 轨迹/4 回合一致。采用拆分以复用代码，不视为拆分本身提速。切镜基准改用 `cargo build -p rallycut-core --release --locked`。

### 27 原生 WAV 冲击检测（基线 `6adc756`）

同一份 FFmpeg 16 kHz 单声道 PCM16 WAV，比较 Python `impact_times` 与 release `--audio-impacts`（含启动、JSON，不含提取 WAV）。首次复数 FFT 的 ABBA 未预热，demo 9.63 → 212.26 ms（+202.63 ms，+2104%），0041 全片 180.50 → 242.53 ms（+62.03 ms，+34.37%），不采用。改为 realfft，双方各预热一次后 ABBA：

- demo 6.523/18.422/17.638/6.346 ms，6.434 → 18.030 ms（+11.596 ms，+180.2%）。
- 0041 全片 180.316/169.967/168.983/179.166 ms，179.741 → 169.475 ms（−10.266 ms，−5.71%）。

两种实现的 39/1087 个时间戳均逐项一致。采用实数 FFT 用于 Rust 路径，短片额外启动仍有成本。demo 全 worker ABBA 2.4645/2.0240/2.4619/4.3496 s，3.407 → 2.243 s（−1.164 s，−34.17%），257.99 → 391.90 FPS（+133.91，+51.90%），30 轨迹、4 回合一致；样本波动大，整条路径差异不能归因于音频。非原生路径仍需要 Python。

### 26 桌面安装版默认 Rust（基线 `315f0d5`）

取代第 25 项的手动启用步骤。Go 只从本次安装的 macOS `Contents/Helpers/rallycut-engine` 或 Windows 受管 runtime `engine/rallycut-engine.exe` 查找，不搜索 PATH。默认要求未旋转、固定宽高分别为 128/72 整数倍且不超过 8192、H.264/HEVC、扩展名 mp4/m4v/mov/mkv/avi/ts/m2ts。其他输入、没有安装引擎或显式 decoder 走兼容路径；不在推理异常时切换。`RALLYCUT_NATIVE_ENGINE` 未设置为自动，显式空字符串禁用，绝对路径强制使用本地构建。Apple Silicon 且包已验证时用原生 Core ML；Intel/Windows 或未转换时 Rust 发送有序 uint8 批次给已安装的模型适配器。双方均用正式 Python 几何、跟踪、音频与回合。不能删除这些代码、准备环境或独立 skill 的分析入口。

M5 Max，使用实际通用包内的二进制，计时范围同 25。Python / 安装版 Rust / Rust / Python；原始秒数：demo 2.5413/2.0259/2.0572/2.4828；0041 全片 259.3876/119.6701/136.9960/295.7926。与本轮 Python 对照，不把第 25 项到本次的机器波动称为新增优化。

|样本|Python → 安装版 Rust|节省|FPS|增量|
|---|---|---|---|---|
|demo|2.512 → 2.042 s|0.470 s (18.73%)|349.91 → 430.55|+80.64 (+23.04%)|
|0041 全片|277.590 → 128.333 s|149.257 s (53.77%)|158.27 → 342.35|+184.08 (+116.30%)|

包内引擎六片新鲜分析与 Python 基准的最终轨迹、回合、几何、事件和音频冲击数一致，244/3/11，F1 97.21% → 97.21%（0 pp）。解压通用 zip 后验证签名，在包目录用 Go 嵌入 worker 自动选中 Rust，验证预览、取消，并单测 portable CPU 路径。macOS x86_64 切片仅在 Apple Silicon 上转译解码；Windows x64 PE 和 DLL 已交叉编译，发布 workflow 要求在 Windows runner 再验证预制包真实 CPU 推理和安装器，本地未确认 Windows 安装。

```bash
rustup target add aarch64-apple-darwin x86_64-apple-darwin
just package-macos
engine=build/release/RallyCut.app/Contents/Helpers/rallycut-engine
.venv/bin/python scripts/benchmark_worker.py --engine "$engine" --video "$VIDEO" --fraction 1
.venv/bin/python scripts/benchmark_worker.py --engine "$engine" --verify-library  # RALLYCUT_LABELS_DIR
# macOS + mingw-w64：仅构建 Windows 引擎，不是 NSIS 安装器
rustup target add x86_64-pc-windows-gnu
bash scripts/build-native.sh x86_64-pc-windows-gnu
```

### 25 桌面 worker 全任务（基线 `e547568`，开发者显式 opt-in）

M5 Max。A 默认 Python Core ML 子进程，B Rust 双缓冲、切镜、逐批有序点 + Python 按需几何和共享跟踪/回合。`scripts/benchmark_worker.py --video "$VIDEO" --fraction 1`（亦支持 1/10 和 1/5）。ABBA，墙钟从 FFmpeg 提取音频到 worker 退出，含模型启动、实时预览、轨迹、回合和 JSONL 输出；不含 Go 项目、UI、缓存或导出。FPS = 分析帧 / 平均墙钟秒。

|视频|原始秒数 ABBA|A → B 均值 s|节省|A → B FPS|增量|
|---|---|---|---|---|---|
|demo|2.6679/2.3904/1.9969/2.4983|2.583 → 2.194|0.389 (15.08%)|340.29 → 400.70|+60.41 (+17.75%)|
|0041 前 1/10|26.6470/9.6973/10.9330/31.5636|29.105 → 10.315|18.790 (64.56%)|150.90 → 425.78|+274.88 (+182.16%)|
|0041 前 1/5|53.0631/22.4917/27.6950/53.2822|53.173 → 25.093|28.079 (52.81%)|165.25 → 350.17|+184.92 (+111.90%)|
|0041 全片|250.7197/127.2023/132.3403/253.5438|252.132 → 129.771|122.360 (48.53%)|174.25 → 338.56|+164.30 (+94.29%)|

全片 43935 分析帧，728 条轨迹，123 个候选（与标注范围内的 122 个不同）。每组最终轨迹、回合、事件、几何、采样/重复/未评分帧、音频冲击数量相同；预览次数随时间预算浮动。`RALLYCUT_LABELS_DIR` 下运行 `.venv/bin/python scripts/benchmark_worker.py --verify-library`，6 部 dev 原片重新提音频并新鲜推理，逐片最终轨迹、回合、事件及桌段与已验证 Python 重放一致。244 TP / 3 FP / 11 FN，F1 97.211% → 97.211%，差 0 pp。不是独立测试集或逐帧检测准确率。

本机 Apple Silicon，已通过准备流程并有验证过的 Core ML 包、Rust 和 FFmpeg 开发库时：

```bash
cargo build --manifest-path engine/Cargo.toml --release --features coreml --locked
export RALLYCUT_NATIVE_ENGINE="$PWD/engine/target/release/rallycut-decode-bench"
RALLYCUT_NATIVE_E2E=1 go test -race ./backend/analysis -run TestNative -v
# 退出旧窗口后，直接启动已重建 app 的可执行文件以传递环境变量
build/release/RallyCut.app/Contents/MacOS/RallyCut
unset RALLYCUT_NATIVE_ENGINE
```

只指定自己验证过的本地可执行文件，路径和内容哈希隔离缓存；重新启动时不设变量即用旧引擎。限默认桌面配置、固定分辨率、正常方向、宽高分别为 128/72 整数倍，未经验证的其他输入不建议启用。实验二进制动态依赖本机 FFmpeg，不随 app/skill 分发；不改变 headless 或默认生产行为。流式批次按帧索引查不可变快照；Go 取消终止本次任务私有进程组。真实嵌入 worker 的流式及取消测试通过，未做 UI 点击验收。

### 24 按需获取几何（`b952f5a`）

`benchmark_native_rallies.py --geometry`：Rust 按截止 PTS 或切镜请求 Python 处理当前完整 BGR，只用正式 ShotMonitor 采样、跟随、重试逻辑；几何按采样帧索引查不可变快照，不从参考缓存取。声音仍用缓存。首轮 0041/0044/0045 的回合及 fzd 轨迹不一致，拒绝。定位到 OpenCV 毫秒往返：0041 的 43935 个 PTS 有 1024 个最低位不同，可能跨过 1 秒采样门限。保持真实 PTS，改为与参考相同的 `seconds*1000/1000`，不放宽最终相等判断。重跑 6/6 全片轨迹、回合、事件与几何分段完全匹配（原 2/6，+4 片，+66.67 个百分点）；F1 97.211% → 97.211%，244/3/11。按 23 表序检测秒数 105.197/12.876/199.757/148.296/178.055/14.626。两轮机器负载不同，未以参考几何耗时作加速基线，完整同口径对照另测。

### 23 六片原生检测接入正式 TrackingStage（基线 `9d47685`）

`RALLYCUT_LABELS_DIR` 指向私有库，`just eval cache --runtime coreml`（0041/0043 命中，另四片新鲜），`just eval run --backend coreml --compare v17 --gate`，再 `.venv/bin/python scripts/benchmark_native_rallies.py`。六片 Rust 全片新鲜检测，逐帧对照已验证 Python L0；切点、运动否决数、采样 PTS (1 µs)、原始点 (1e−12) 通过，使用参考几何、时间和音频，仅替换点后 `detection_cache.replay` 的轨迹、回合、事件全部一致，未写混合缓存。dev 标注 255，TP/FP/FN 244/3/11 → 244/3/11，F1 97.211% → 97.211%（0 个百分点），单片无下降。非独立测试集。

|片|分析帧|原始点|切镜/否决|原生检测 s|正式下游重放 s|
|---|---:|---:|---:|---:|---:|
|0041|43935|13843|0/0|122.260|0.390|
|0043|4776|1778|0/0|14.105|0.069|
|fzd|93081|28387|48/1658|192.199|0.588|
|0044|44892|23604|0/0|148.330|0.580|
|0045|56754|28622|0/0|186.838|0.567|
|he|8568|2916|0/0|14.658|0.081|

252006 帧、99150 点。此项是准确率门禁，分项秒数仅供定位，不能与含几何、声音的 Python 全任务相除；速度对照见 22。正式 Python 跟踪与分段仅约 2.28 s，不另写一套规则。

### 22 自主切镜到原始点（`f0c9dbc`）

M5 Max，按 20 构建，`benchmark_heatmaps.py --autonomous --video "$VIDEO" --fraction 1/10`，另跑 1/5 和 demo 全片。A Python 真实切镜、B Rust points 预置切点、C Rust autonomous 自算，均无几何；ABC/CBA 两次均值。C 按 PTS 门控并保留前一帧，候选上计算灰度面积缩放、Hann 窗相位相关、5×5 质心与双线性平移残差。限宽高分别整除 128/72 的紧密 BGR。修复第 21 项添加 lib 后独立 coreml-bench 链接。

|样本|A/B/C 秒|A→C FPS，差值|A→C 节省时间|B→C 额外耗时|
|---|---|---|---|---|
|demo|1.777/1.471/1.485|494.63→591.94 +97.31 (+19.67%)|0.292 s (16.44%)|0.014 s (+0.92%)|
|0041 1/10|35.106/17.512/18.500|125.11→237.41 +112.30 (+89.76%)|16.606 s (47.30%)|0.988 s (+5.64%)|
|0041 1/5|65.214/34.069/43.575|134.74→201.65 +66.91 (+49.66%)|21.639 s (33.18%)|9.506 s (+27.90%)|

1/5 原始秒数 60.6043/28.2420/35.8469/51.3036/39.8969/69.8238，波动大。三组切点、帧序、PTS、热图及 321/1411/3119 点按 20 容差一致。合成平移否决与硬切通过；未证明阈值附近和真实手持场景通用等价。仅实验。

### 21 切镜候选 Rust 快速路径（基线 `bf89d6b`，独立模块）

M5 Max，`cargo build --manifest-path engine/Cargo.toml --lib --release --locked`；`.venv/bin/python scripts/benchmark_shots.py --video "$VIDEO" --fraction 1/10`（另测 1/5，demo 用 1）。同一 OpenCV BGR 帧交替先后调用，单轮累计 ms。候选列另在热缓存复算所有帧；监视器列为生产 `ShotMonitor(geometry=False).push` → 仅替换缩略图和候选判断，含 ctypes、时间门限和按需 Python 运动复核，不含解码、安装测试替身、球桌或模型。两列不可相加或相减。

|样本 / 解码帧|候选 Python → Rust|节省 ms|监视器 Python → 混合|节省 ms|
|---|---:|---:|---:|---:|
|demo 882|12.532 → 3.067|9.465 (75.53%)|18.293 → 5.603|12.690 (69.37%)|
|0041 前 1/10 4394|102.635 → 20.672|81.963 (79.86%)|278.904 → 50.584|228.320 (81.86%)|
|0041 前 1/5 8788|168.648 → 36.313|132.335 (78.47%)|372.684 → 74.301|298.383 (80.06%)|

32×18 灰度逐像素、候选标志、否决计数、逐帧快照一致。demo 第 148、514 帧切镜；0041 两段均无候选，不能证明召回。合成纹理平移被否决一次，随后 3 s 硬切保留。仅支持宽为 64、高为 36 的整数倍的紧密 BGR，其他布局明确报错；直方图用计数直接求系数，阈值极近处未证明等价。保留实验，未接入第 20 项，尚无原生运动补偿或整条路径加速结论。

### 20 Rust 双缓冲接入取峰（基线 `2cb929c`）

M5 Max，`cargo build --manifest-path engine/Cargo.toml --release --locked --features coreml` 后 `.venv/bin/python scripts/benchmark_heatmaps.py --points --video "$VIDEO" --fraction 1/10`（另测 1/5，demo 用 1）。A = Python 子进程前向 + 生产 postprocess，B = 原 Rust parallel 止于热图，C = Rust points 在同一模型线程取峰并收集有效帧坐标。沿用 17 的 16/4 线程、切点重放、计时边界和 ABC/CBA 两次平均；不计 JSON 序列化、模型装卸、切镜计算、跟踪与回合。A→C 是同输出路径对比；B→C 是增加工作量的墙钟差，不是取峰 CPU 时间。

|样本|A / B / C 均值 s|A → C FPS|吞吐增量|节省耗时|B → C 耗时 / FPS 变化|
|---|---:|---:|---:|---:|---:|
|demo 全片|1.669 / 1.293 / 1.354|526.70 → 649.07|+122.37 (+23.23%)|0.315 s (18.85%)|+0.061 s (+4.74%) / −30.79 (−4.53%)|
|0041 前 1/10|28.088 / 11.291 / 11.647|156.36 → 377.10|+220.74 (+141.17%)|16.441 s (58.54%)|+0.356 s (+3.15%) / −11.89 (−3.06%)|
|0041 前 1/5|49.727 / 23.846 / 25.300|176.71 → 347.31|+170.60 (+96.55%)|24.427 s (49.12%)|+1.454 s (+6.10%) / −21.18 (−5.75%)|

原始秒数（ABC/CBA）：demo 1.6169/1.2587/1.3593/1.3492/1.3271/1.7208；1/10 26.5012/8.9661/10.8789/12.4146/13.6151/29.6751；1/5 50.5863/21.1422/24.4105/26.1898/26.5495/48.8674。B 的波动超过 B→C 均值差，不据此断言稳定开销。

另跑热图逐批 SHA-256 全匹配；按表序 879/4392/8787 帧、74/366/733 批、321/1411/3119 个原始点。逐帧顺序、数量、坐标及置信度（绝对容差 1e-12）、PTS（≤1 µs）通过，包括 demo 两次切镜及尾批。保留实验，不切换生产路径；未测回合准确率。

### 19 视频到原始检测点：Python 参考基线（`9d1659c`）

M5 Max，`.venv/bin/python scripts/benchmark_heatmaps.py --video site/public/media/rallycut-demo.mp4 --fraction 1 --python-peak-cost`。沿用 17 的切点重放和计时范围，A 只产热图，B 增加生产 `postprocess` 并收集逐帧原始点；ABBA，A 1.62595 / 1.63105 s，B 1.65030 / 1.65030 s。均值 1.62850 → 1.65030 s（+21.805 ms，+1.34%），539.76 → 532.63 FPS（−7.13，−1.32%）。879 帧、321 点，帧序与 PTS 通过，两次点序列 SHA-256 `0d9a88c945b5d93259554f6f978089bb876c04aba6117ab8ad2ce75ee6762f41`。这是有并行重叠的额外墙钟开销，不是取峰 CPU 时间；尚未比较 Rust 整条检测路径。

### 00–18 历史 checkout 补测（截至 `47b78be`）

在独立 worktree 从 `6615761` 依次 checkout 下表各版本，最后切回 `47b78be`。M5 Max，本地同一权重和 Core ML 包，固定公开 demo（1280×720，29.439 s），不复用旧速度。差值 = 后 − 前，百分比 = 差值 / 前；秒、ms 越低越好。仅本轮样本，不覆盖下方长片和原始记录，不跨行累乘。按版本顺序跑，未随机化，微小差异不能视为确定收益。

|项 / checkout|同口径基线 → 新值|差值|解释|
|---|---:|---:|---|
|00 `ba700e9`|`6615761` 608.680 → 607.225 FPS|−1.455 (−0.24%)|新增驱动，非优化|
|01 `3f5a38e`|`ba700e9` 607.225 → 606.980 FPS|−0.245 (−0.04%)|满批控制；尾批修复见 01，不以速度评价|
|02 `9cbe8e0`|`3f5a38e` 606.98 → 613.43 FPS|+6.45 (+1.06%)|减少复制|
|03 `b42d367`|`9cbe8e0` 613.43 → 615.61 FPS|+2.18 (+0.36%)|仅文档，波动；原型未提交|
|04 `645e389`|`b42d367` 3.4792 → 3.15515 s|−0.32405 (−9.31%)|只加驱动，无运行时代码变化|
|05 `a90e219`|`645e389` 3.15515 → 2.45870 s|−0.69645 (−22.07%)|减少子进程导入|
|06 `e45d816`|`a90e219` 2.45870 → 2.59955 s|+0.14085 (+5.73%)|短片退步；0041 全片原测 −20.1%|
|07 `a84a1c0`|`e45d816` 2.59955 → 2.57150 s|−0.02805 (−1.08%)|仅增加区间选项，本次不截短|
|08 `d8b410f`|OpenCV BGR 1562.36 → 1476.73 FPS|−85.63 (−5.48%)|串行转换短片较慢|
|09 `2188008`|`d8b410f` 1476.73 → 3431.21 FPS|+1954.48 (+132.35%)|4 worker BGR|
|10 `c32f429`|OpenCV affine 970.79 → 988.53 FPS|+17.74 (+1.83%)|含解码|
|11 `8616e3f`|Python CHW 857.29 → 975.36 FPS|+118.08 (+13.77%)|含解码|
|12 `a0f8db9`|`8616e3f` 975.36 → 1908.54 FPS|+933.18 (+95.67%)|CHW；仿射 867.19 → 420.97 ms，−446.23 ms (−51.46%)|
|13 `49cf9d3`|`a0f8db9` 1908.54 → 1907.23 FPS|−1.31 (−0.07%)|仅文档，非融合版|
|14 `0626e73`|NumPy 打包 93.068 → Rust 组批 6.958 ms|−86.110 (−92.52%)|模块参考，输入布局及计时范围不同，非纯复制加速比|
|15 `ae9419a`|NumPy 82.273 → Rust 58.006 ms|−24.267 (−29.50%)|Python 已转 FP32；Rust 含 uint8 转换|
|16 `c2ee7d4`|Python 772.12 → 原生 808.16 FPS|+36.04 (+4.67%)|独立前向，46 窗匹配|
|17 `b1fc4e2`|Python 512.26 → 双缓冲 648.10 FPS|+135.85 (+26.52%)|串行 500.47 → 并行 +147.64 (+29.50%)，74 批热图一致|
|18 `47b78be`|OpenCV 4461.68 → Rust 22364.41 FPS|+17902.74 (+401.26%)|前 120 帧取峰，61 点通过|

复核方法及原始样本（按行顺序）：

- 00–03 使用 `47b78be` 的 `scripts/benchmark_detector.py --modes coreml` 临时置于各快照 scripts 下，导入该版 vision。每版两次取 FPS 均值，含父版：611.66/605.70，609.52/604.93，607.11/606.85，610.72/616.14，618.65/612.57。输入摘要前缀 96811d2。满批不覆盖尾批。
- 04–07 同法 `profile_coreml.py`，两次新进程秒数均值，含父版：3.7502/3.2082，3.1544/3.1559，2.4196/2.4978，2.6337/2.5654，2.5643/2.5787。检测和回合摘要前缀均 b4fa2ca / 1fcddb1。
- 08–15 各版 `cargo build --manifest-path engine/Cargo.toml --release --locked`，`rallycut-decode-bench "$DEMO" 29.439 MODE 16 4`（08 省略 4），模式依次 bgr/bgr/affine/chw/chw/chw/batch/fp32，后两项 stdin `[148,514]`。三次秒数中位数，08–13 按 882 帧计算，逐帧哈希另跑与 `47b78be` 的 `benchmark_rust.opencv` 一致。OpenCV 三种模式中位秒数 0.564531/0.908538/1.028830，Rust 08–15 为 0.597265/0.257052/0.892234/0.904279/0.462133/0.462451/0.486280/0.515734。14–15 另跑各版 `benchmark_batches.py --fraction 1`（15 加 `--fp32`），879 帧 74 批、PTS 差 0、张量一致。模块取各自计时中位数；NumPy 参考在 `ae9419a` 的 `reference(...,True)` 分别计 `ascontiguousarray` 和 `normalize_input`，三轮合计 ms 为 93.068/93.034/93.498 和 84.467/82.273/81.115；Rust 打包含窗口管理，不含切镜计算。
- 16–18 加 `--features coreml`，按各节驱动；17 取 A/B/C/C/B/A 各两次均值。03、13 的撤回代码不在 Git，只有当时记录能比较原型：03 的 617.6 → 601.8 / 598.8 FPS，−15.8 / −18.8（−2.56% / −3.04%）；13 的 592.60 → 583.17 FPS，−9.43（−1.59%）。

### 18 Rust 独立取峰（基线 `b1fc4e2`）

M5 Max，`cargo build --manifest-path engine/Cargo.toml --release --locked --bin peaks` 后运行 `.venv/bin/python scripts/benchmark_peaks.py "$VIDEO"`。每片前 120 帧，10 个满批；同一 Core ML 输出，Python `RallyBallDetector.peaks` → Rust 八邻域，计取峰到有序坐标，不含传输、模型及解码。单轮短微测，不外推整片。

|样本|耗时 ms|节省|FPS|增量|
|---|---:|---:|---:|---:|
|demo|27.369 → 4.964|22.405 (81.86%)|4384.58 → 24175.48|+19790.90 (+451.38%)|
|0041|24.890 → 5.149|19.741 (79.31%)|4821.19 → 23303.80|+18482.61 (+383.36%)|

61 / 10 个原始点，逐帧数量、顺序、归一化坐标与置信度通过绝对容差 1e-12；另测空图、边缘、斜连、400 面积边界、同分前八及黑边。质量和用 f64 累加，仅对当前 FP16 概率网格预期与 NumPy FP32 求和一致。保留实验，尚未接入全片路径。

### 2026-12-16 · 17 解码到 Core ML 热图，串行与双缓冲（实验引擎）

基于 `c2ee7d4`，同轮重测 A = Python `DetectionRun` OpenCV 预取 + Core ML 子进程，B = Rust 16 解码线程、4 个并行颜色转换线程，提交每批后等预测完成，C = 同 B 但交替使用两块 20.25 MiB FP32 缓冲，预测与下一批预处理重叠。B 的“串行”仅指模型与预处理的关系。M5 Max，固定本机同一已验证包，每次新进程，A/B/C/C/B/A，耗时取两次均值，FPS 按入批帧数除以均值。含首批、尾批，不含模型装卸。三者均重放 Python 预先计算的切镜位置，不含自主切镜、取峰、跟踪和回合；不与第 16 项的纯前向比较。另跑哈希核对，逐批热图 FP32 SHA-256、帧序均一致，PTS 差异 <1 µs。

| 样本（入批帧/批/切镜） | A 秒 / FPS | B 秒 / FPS | C 秒 / FPS | A→C 节省时间 | A→C 增加 FPS |
|---|---:|---:|---:|---:|---:|
| demo 全片 879/74/2 | 1.669 / 526.72 | 1.713 / 513.05 | 1.311 / 670.34 | 0.358 s (21.42%) | +143.62 (+27.27%) |
| 0041 前 1/10 4392/366/0 | 27.674 / 158.71 | 13.535 / 324.48 | 11.834 / 371.13 | 15.840 s (57.24%) | +212.43 (+133.85%) |
| 0041 前 1/5 8787/733/0 | 52.870 / 166.20 | 27.138 / 323.79 | 25.070 / 350.50 | 27.801 s (52.58%) | +184.31 (+110.89%) |

分解收益（按上表顺序）：A→B −13.67 / +165.78 / +157.59 FPS（−2.59% / +104.45% / +94.82%）；B→C +157.29 / +46.65 / +26.71 FPS（+30.66% / +14.38% / +8.25%）。1/5 原始墙钟 A 57.0815、48.6593，B 26.5618、27.7136，C 23.9794、26.1598 s。A→B 同时改变了解码库、线程调度、模型调用与 IPC，不能只归因于 Rust。保留双缓冲实验，不切换桌面默认值。引擎 JSON 中推理模式的 batch_seconds 含排队等待，不能与前向相加。

```bash
cargo build --manifest-path engine/Cargo.toml --release --locked --features coreml
.venv/bin/python scripts/benchmark_heatmaps.py --video site/public/media/rallycut-demo.mp4 --fraction 1
.venv/bin/python scripts/benchmark_heatmaps.py --video "$VIDEO" --fraction 1/10
.venv/bin/python scripts/benchmark_heatmaps.py --video "$VIDEO" --fraction 1/5
```

### 2026-12-16 · 16 Rust 经 Objective-C 调用原生 Core ML（独立实验）

基线 `ae9419a` 的 `vision/backends.py:CoreMLBackend.predict` 加复制到预分配输出，对比 Rust `coreml-bench` 同步预测并写回 FP32 缓冲。M5 Max，macOS 15+，同一经 `sidecar_ok` 核验的本地包、ALL 计算单元，输入为各片前 120 帧预归一化的 FP32，返回主机 FP32 热图。Python / 原生 / 原生 / Python，每段 20 批，每批 4 窗共 12 帧，每端累计 480 帧。原生计时在进程内部，排除传输；两端均不计解码、归一化、测试 IPC、启动和取峰。不是第 15 项的预处理 FPS，也不是桌面总速度。

| 素材 | Python → 原生 FPS | 差值 / 提升 | 等量前向耗时节省 | 批 P50 / P95 ms（旧 → 新） |
|---|---:|---:|---:|---|
| 公开 demo | 771.43 → 822.79 | +51.36 / +6.66% | 6.24% | 15.78 / 16.26 → 14.37 / 15.42 |
| 0041 | 776.74 → 822.89 | +46.15 / +5.94% | 5.61% | 15.59 / 16.10 → 14.41 / 15.59 |

两片各验 10 个满批及 1/2/3 窗尾批，46 窗（含重复输入），有限值、FP32 位模式均一致。模型初始化（不含框架导入）demo 370.74 → 358.69 ms（−12.05），0041 381.29 → 375.23 ms（−6.06）；首次调用 103.73 → 88.65 ms、111.09 → 76.64 ms。启动每配置仅一次且 Python 先加载，缓存可能偏向后者。保留实验，不替换生产路径。

```bash
cargo build --manifest-path engine/Cargo.toml --release --locked --features coreml --bin coreml-bench
.venv/bin/python scripts/benchmark_coreml_native.py
.venv/bin/python scripts/benchmark_coreml_native.py --video "$VIDEO"
```

### 2026-12-16 · 15 Rust FP32 归一化（实验引擎）

基于 `0626e73`，复用 20.25 MiB 浮点工作区，按 RGB 通道依次执行 FP32 除 255、减均值、除标准差，尾批只暴露有效窗口。按 14 构建后，`.venv/bin/python scripts/benchmark_batches.py --video "$VIDEO" --fraction 1/10 --fp32`，另测 `1/5`。Python 正式 `DetectionRun` 批次经 `pretrained.normalize_input` 转为小端 FP32，逐批 SHA-256、帧序与 Rust 一致，PTS 偏差 <1 µs。公开 demo 全片（2 次切镜、74 批、尾批 1 窗）uint8 和 FP32 均通过。

M5 Max，16 解码线程、4 转换线程，哈希另跑。`0041` 前 1/10 的 4,392 入批帧、366 批：6.628 s / 662.61 FPS，归一化 0.283 s；前 1/5 的 8,787 入批帧、733 批（尾批 1 窗）：14.586 s / 602.42 FPS，归一化 0.616 s。各一次，解码至浮点输入，仍使用 Python 切镜位置，未计入切镜计算及模型前向。工作负载和系统波动不同，不与第 14 项推算提速。

### 2026-12-16 · 14 Rust 三帧窗口与批次缓冲（实验引擎）

`49cf9d3` 后新增 `batch` 模式：4 个非重叠三帧窗复用约 5.06 MiB uint8 缓冲；跨批去重，切镜清去重历史、丢未满窗，完整窗仍保留，尾批只送完整窗。`cargo build --release --locked --manifest-path engine/Cargo.toml` 后运行 `.venv/bin/python scripts/benchmark_batches.py --video "$VIDEO" --fraction 1/10`。从 Python `DetectionRun` 截取正式生成器，向 Rust 传入切镜帧号，不传批次答案。先对照每批帧序、CHW SHA-256 和所有解码 PTS，再单独测 Rust 解码至组批（16 解码线程、4 转换线程）。不含自主切镜检测、归一化或模型前向。

| 样本 | 解码 / 入批帧 | 批数 / 末批窗数 | 切镜 | 墙钟 s | 入批 FPS | push 累计 s |
|---|---:|---:|---:|---:|---:|---:|
| 公开 demo 全片 | 882 / 879 | 74 / 1 | 2 | 0.520 | 1691.44 | 0.007 |
| 0041 前 1/10 | 4394 / 4392 | 366 / 4 | 0 | 13.310 | 329.98 | 0.038 |
| 0041 前 1/5 | 8788 / 8787 | 733 / 1 | 0 | 20.334 | 432.14 | 0.097 |

三组均逐批一致，PTS 最大差异 <1 µs。另在前 1/10 交错跑 CHW / Batch / Batch / CHW 为 9.875 / 10.373 / 10.388 / 10.063 s。本轮新增功能，不宣称提速；实际墙钟波动大于单独组批计时。

### 2026-12-16 · 13 转换线程内融合仿射和 CHW（未采用）

`a0f8db9`，M5 Max，`0041` 前 1/10，16 解码线程。试将全尺寸 BGR 留在各转换线程，执行同一仿射及 RGB 排列后只回传连续 CHW。按执行顺序，原 4 线程 / 融合 4、6、8 / 原 4 分别为 692.31 / 632.98 / 619.43 / 589.96 / 572.43 FPS，波动较大。固定 4 线程交错复测：融合 605.92、原 597.82、原 587.38、融合 560.42 FPS。融合均值 583.17，原 592.60；另验融合 4 线程全部 4,394 帧与 Python `prepare_frame` 的 CHW 哈希相同，PTS 差异 <1 µs。没有稳定吞吐收益，不扩大样本，撤回原型并重建基准。

### 2026-12-16 · 12 Rust 仿射内部像素快速路径（实验引擎）

`8616e3f` 对照。双线性四邻域完全在图内时仅检查一次范围，复用上下行切片；边缘仍逐点补零。`0041`、16 解码线程、4 转换线程、`chw`。1/10 旧新新旧，解码至 CHW 墙钟 6.64 / 7.24 / 9.22 / 9.04 s，仿射 5.41 / 2.89 / 3.22 / 6.89 s。1/5 新旧旧新，墙钟 23.17 / 16.55 / 16.76 / 15.12 s，仿射 6.63 / 13.61 / 13.47 / 6.31 s，进程 CPU 秒 174.77 / 180.83 / 182.46 / 173.45。保留约减半的仿射阶段耗时和较低 CPU 成本；两组整体墙钟均值反而变慢，未证实吞吐改善。两段 `--chw --audit` 与 Python 逐帧字节一致、PTS 偏差 <1 µs。新增黑边与右下角插值测试。

### 2026-12-16 · 11 Rust RGB CHW 连续输入（实验引擎）

基于 `c32f429`，复用三个通道的连续 uint8 缓冲。`.venv/bin/python scripts/benchmark_rust.py --video "$VIDEO" --threads 16 --workers 4 --chw`，另加 `--fraction 1/5`，分别追加 `--audit` 与 `RallyBallDetector.prepare_frame` 的连续化输出比较。M5 Max，`0041` 前 4,394 / 8,788 帧哈希全部一致，PTS 偏差 <1 µs。

从解码到单帧连续 RGB CHW，各单次：1/10 Python 163.39 vs Rust 608.11 FPS；1/5 Python 50.527 s / 173.93 FPS vs Rust 13.574 s / 647.40 FPS，累计 CPU 127.57 vs 158.23 s。Rust 仿射累计 11.127 s，通道排列仅 0.109 s，优先优化前者。未含切镜、组窗、归一化或模型执行；与 10 的输出口径不同。

### 2026-12-16 · 10 Rust 定点仿射缩放（实验引擎）

基于 `2188008` 的有序 BGR 输出，按 `prepare_frame` 的 float32 矩阵预计算逆向采样表，双线性插值、越界填零、复用 512×288 BGR 缓冲。`.venv/bin/python scripts/benchmark_rust.py --video "$VIDEO" --threads 16 --workers 4 --affine`，另加 `--fraction 1/5` 扩大验证，分别追加 `--audit` 单测逐帧哈希。

M5 Max，`0041`，解码至缩放后 BGR，每配置各一次。1/10 OpenCV 163.25 vs Rust 597.32 FPS；1/5 OpenCV 51.264 s / 171.43 FPS vs Rust 14.514 s / 605.47 FPS（3.53 倍），累计 CPU 132.33 vs 169.26 s。Rust 仿射累计 12.124 s，与转换重叠。1/10、1/5 共用前缀（4,394 / 8,788 帧）、公开 demo 前 89 帧、合成 640×480 FFV1 全 25 帧均无 BGR 哈希差异，PTS 偏差 <1 µs。尚未含 RGB CHW、镜头监测和推理，不等价于完整分析。

### 2026-12-16 · 09 Rust 并行颜色转换（实验引擎）

对照 `d8b410f` 的串行策略（本轮 `--workers 0`）。沿用 08 的 M5 Max 和 `0041`，固定 16 个解码线程；每个转换线程独占 swscale 上下文，轮转分发 AVFrame，按输入顺序收回 BGR 并循环使用缓冲。每线程最多两个未收回任务。仅测解码到全尺寸 BGR，不含模型、切镜或跨进程传输。各配置每段一次，CPU 秒为累计值，`swscale_seconds` 是多个线程耗时之和。

| 转换线程 | 1/10 FPS | 1/5 FPS | 1/5 墙钟 s | 1/5 CPU s |
|---|---:|---:|---:|---:|
| OpenCV | 202.98 | 203.85 | 43.111 | 118.18 |
| 0（串行） | 232.31 | 231.98 | 37.882 | 111.48 |
| 1 | 227.13 | — | — | — |
| 2 | 400.70 | — | — | — |
| 4 | 684.73 | 692.32 | 12.694 | 144.70 |
| 6 | 675.60 | 657.68 | 13.362 | 152.31 |
| 8 | 642.77 | — | — | — |

4 线程在两段均最快，1/5 吞吐为串行 2.98 倍，累计 CPU 时间增加约 30%。另跑像素审计：1/5 共 8,788 帧（0/4/6），公开 demo 完整 882 帧（自动解码线程，转换 1/2/4/6/8），逐帧 BGR SHA-256 均与 OpenCV 一致，PTS 最大差异低于 1 微秒。未切换桌面默认路径；接入模型前需复测 CPU 争用。

```bash
cargo build --release --locked --manifest-path engine/Cargo.toml
.venv/bin/python scripts/benchmark_rust.py --video "$VIDEO" --threads 16 --workers 0 1 2 4 6 8
.venv/bin/python scripts/benchmark_rust.py --video "$VIDEO" --fraction 1/5 --threads 16 --workers 0 4 6
.venv/bin/python scripts/benchmark_rust.py --video "$VIDEO" --fraction 1/5 --threads 16 --workers 0 4 6 --audit
```

### 2026-12-15 · 08 Rust FFmpeg 解码实验（未接入生产）

独立 `engine/` Cargo workspace，首版单二进制。POSIX、Rust、pkg-config、libclang、FFmpeg 8 开发库（avformat/avcodec/avutil/swscale），沿用项目 Python 环境和 ffprobe。单视频流、无旋转、起始时间已知的本地视频。代码按解码时间戳和流 time_base 比较，从流起点计秒；不按 FPS 推算。运行：

```bash
cargo build --release --locked --manifest-path engine/Cargo.toml
.venv/bin/python scripts/benchmark_rust.py --video "$VIDEO" --threads 0 4 8 16
.venv/bin/python scripts/benchmark_rust.py --video "$VIDEO" --fraction 1/5 --threads 0 16
.venv/bin/python scripts/benchmark_rust.py --video "$VIDEO" --fraction 1/5 --threads 0 16 --audit
```

M5 Max，`0041` 1080p HEVC 10-bit，前 1/10 共 4394 解码帧，前 1/5 共 8788 帧（非模型三帧窗）。各单次，打开文件到解码结束，不含推理、预取、哈希或子进程启动。CPU 秒取进程 user+system 差值，Rust 含启动和 JSON 输出，CPU% 为近似值。仅全尺寸 BGR 输出可横比；OpenCV 内置 avcodec 61.19.100，Rust 链接 62.11.100，差异不能单归于语言。

| 路径 | 1/10 FPS | 1/5 FPS | 1/5 墙钟 s | 1/5 CPU s |
|---|---:|---:|---:|---:|
| OpenCV BGR | 195.95 | 192.21 | 45.720 | 124.88 |
| Rust BGR 自动 | 213.72 | 220.57 | 39.843 | 117.39 |
| Rust BGR 4 / 8 线程 | 206.80 / 218.24 | — | — | — |
| Rust BGR 16 线程 | 221.65 | 225.90 | 38.901 | 114.52 |
| Rust 只解码 | 734.19 | 728.57 | 12.062 | 93.13 |
| Rust 直接缩至 512×288 BGR | 551.72 | 566.42 | 15.515 | 105.34 |

另跑 `--audit`，逐帧 SHA-256 比较有效像素（不含行填充），1/10 自动、1/5 自动和 16 线程、公开 demo 全片 882 帧自动均零差异，PTS 最大差异低于 1 微秒。1/5 自动线程全尺寸 swscale 调用累计 39.57 s，与多线程解码重叠。优先尝试并行颜色转换，非盲目增加解码线程。直接缩小仅为 16:9 双三次实验，不等价于现有仿射预处理，也未计入切镜/几何；不据此声称模型提速或准确率不变。

### 2026-12-15 · 07 长片快速迭代

日常 A/B 用 `.venv/bin/python scripts/profile_coreml.py --video <原片> --fraction 1/10`，有收益再用 `--fraction 1/5` 复核，最终验收用 `--fraction 1`（兼容旧命令，省略仍跑全片）。按原片时长取连续开头，依据解码 PTS 停止，不切文件、不转码、不抽帧。只对比同片同比例的帧数、原始检测和回合摘要；截断会改变最后的回合边界，片段不能代替全量准确率回归。

`0041` 前 146.596 s，4,392 分析帧，单次视觉分析 30.39 s，流水线 148.74 FPS。相对 06 的全片测试耗时约 1/8；两次覆盖范围不同，不能据此判定算法性能变化。

### 2026-12-15 · 06 OpenCV 单帧预取

`a90e219` 对照，M5 Max，Core ML 子进程，`scripts/profile_coreml.py --video <0041 原片>` 各跑一次。全片 24:26、1080p HEVC、30000/1001 fps，43,935 分析帧。`analyze` 308.48 → 246.47 s（耗时 -20.1%），画面流水线 307.50 → 245.52 s（142.9 → 178.9 FPS）；生产阶段 304.60 → 245.41 s，前向 81.42 → 75.57 s，阶段重叠。单次同片结果不外推到其他设备和编码；不含音频和桌面。

默认 OpenCV 流水线用单独线程读下一帧及其 PTS，最多预取一帧，当前帧切镜判断、缩放依旧顺序执行。先回收预取线程再释放解码器。串行及 VideoToolbox 路径不预取。全片原始检测（含帧序、PTS）及回合 SHA-256 分别与基准一致。

另用 `just eval cache --runtime coreml --video 0041 --video 0043` 新鲜推理并核对回放，再 `just eval run --backend coreml --video 0041 --video 0043 --compare v17 --gate`。按 [标注库](evaluation.md) 覆盖范围，0041 前 22:20 为 122/0/0，0043 前 2:40 为 16/0/0，边界准分别 84%、88%，通过门禁。未重测其余四片。视觉单测 171 项中 10 跳过，其余通过。

### 2026-12-15 · 05 跳过推理子进程中的 Torch 转换依赖

仅在独立 `serve` 入口让 coremltools 视可选 Torch 为未安装；不影响父进程回退或模型转换。单独导入 coremltools 的进程耗时 1.339 → 0.348 s。对照 `645e389`，按 04 方法新跑 2.7259 / 2.7886 / 2.8040 s，三次中位数 3.5485 → 2.7886 s（-21.4%）。六次原始检测与回合摘要完全相同。交错复测旧/新/新/旧 3.514 / 2.713 / 2.718 / 3.321 s；流水线分别 2.026 / 2.017 / 2.025 / 1.892 s，收益来自启动，未证实稳态提速。

Core ML 模块 6 项测试通过。`0043` 新鲜 Core ML 推理重建 L0，重放一致，v17 门禁通过（16/0/0，边界准 88%）；未重跑其余五片。

### 2026-12-15 · 04 短片新进程基准

`b42d367` 运行 `.venv/bin/python scripts/profile_coreml.py` 三次（每次独立进程，默认 demo 全片，879 分析帧，含模型初始化与逐帧摘要，不含 ffprobe、音频和桌面）。`analyze` 3.4648 / 3.5549 / 3.5485 s，首批 120–128 ms，最后单窗 69–77 ms，未复现历史 7.89 s。新进程不等于清空系统编译缓存。工具输出每批窗口数/毫秒、阶段耗时、原始点含帧序与 PTS 的 SHA-256、回合 SHA-256。

### 2026-12-15 · 03 复用归一化工作区（未采用）

对照 `9cbe8e0` 的 617.6 FPS。子进程预分配 FP32 工作区，uint8 直接除以 255 写入再原地减均值、除标准差：601.8 FPS；改成先 copyto 再原地除以 255：598.8 FPS。两种实现的六组热图哈希均与对照一致，但都未显示吞吐收益，撤回实验代码。最终 Core ML 两个测试模块共 6 项通过。

### 2026-12-15 · 02 减少 Core ML 输入与输出复制

对照 `3f5a38e`：连续 FP32 输入不再强制复制，单块输出不再 concatenate；父进程仍复制共享输出，避免异步覆盖。每完整批省去 20.25 + 6.75 MiB 的显式复制。594.0 → 617.6 FPS（+4.0%，五轮 612.1–617.9），六种窗口数的热图 SHA-256 前 16 位全部一致。

### 2026-12-15 · 01 修复 Core ML 尾批

原实现用最后一个窗口覆盖整个 2/3 窗尾批；改为只补空位。模拟恒等模型验证 1–8 窗顺序。真实同片 1/4 窗热图不变，2/3/6/7 按预期变化。完整批 599.8 → 594.0 FPS，只作纠错，不计提速。基准提交 `ba700e9`。

## 可复用的检测基准（旧模型数据，M5 Max，macOS 26.6）

```bash
.venv/bin/python scripts/benchmark_detector.py --repeats 5 > /tmp/detector.json
# 可指定 --video PATH；单后端用 --modes mps、--modes coreml 或 --modes cpu
# 配好 RALLYCUT_LABELS_DIR 后，另测回合效果
just eval run --backend mps --compare v17 --gate
just eval run --backend coreml --compare v17 --gate
```

需本地权重和所选后端（Core ML 需已转换包）。默认用 `site/public/media/rallycut-demo.mp4` 前 120 帧，按解码顺序每 3 帧一窗、4 窗一批，不模拟切镜；核对 JSON 中输入和权重哈希。预热 3 批，计时 50 批 `predict_heatmaps`，含归一化、传输、同步取回和可能的 IPC，不含解码、缩放、取峰、跟踪。初始化和首批另列；同进程可能复用导入和编译缓存，比较启动开销请分进程跑。以下是一次结果，非性能门限。

| 配置 | 帧/s | 批延迟 P50/P95 ms |
|---|---:|---:|
| MPS FP32 | 242.41 | 48.99 / 53.02 |
| MPS FP32 channels_last（含布局转换） | 215.56 | 55.26 / 58.68 |
| Core ML FP16 子进程 | 548.08 | 21.54 / 24.68 |

首轮逐帧原始检测均共 61 点，布局实验与 MPS 完全相同但更慢，不采用。Core ML 有 53 帧坐标或分数不同，逐帧数量相同，双方都只有一个点的 48 帧最大位移 0.270 原片像素。这是数值一致性，不是球检测准确率。另用两套既有 L0 缓存回放，6 个 dev 视频均通过 v17 门禁，回合 TP/FP/FN = 244/3/11，F1 0.972；新后端必须重新生成缓存再评分，见 [evaluation.md](evaluation.md)。

同一 demo 全片 29.439 秒，分进程直接 `neural_analysis.analyze`（无音频、无桌面，879 分析帧），单次 MPS / Core ML 调用墙钟 4.91 / 7.89 秒，流水线 4.38 / 6.25 秒，其中前向 4.32 / 6.20 秒。短片出现与热态相反的结果，不能仅归因于初始化；应逐批记录 batch=1/4 首次和重复调用耗时，再验证固定形状填充与常驻进程。

参考 tensa 的 `crates/cuda/src/graph.rs`（重复提交图回放）和 `crates/metal/src/buffer.rs`（共享存储）。本模型是卷积网络，优先测固定形状、复用归一化缓冲和减少热图复制，不能让下批覆盖仍在后处理的输出。长片另测解码瓶颈。CUDA Graph 需 NVIDIA 实机与支持该执行路径的后端验证，本次未测。

## 2026-11：实时预览限额与 Apple silicon Core ML

同一场 50 分钟观众视角比赛（1080p H.264，93,081 个分析帧），M5 Max，同一驱动脚本模拟桌面 worker（含实时候选回调与 JSON 序列化，不含声音融合与 Go 指纹校验）。每行是一次新进程整场运行；单次测量，温度与后台负载会带来几个百分点波动。

| 版本 | 墙钟 | 画面 FPS | 前向 | 解码线程 | 后处理线程 | 实时预览重算 |
|---|---:|---:|---:|---:|---:|---|
| 旧：每 2 秒视频全量重算预览，MPS FP32 | 586.9 s | 158.8 | 585.6 s | 496.3 s | 273.9 s | 1,108 次请求全部重算 |
| 新：预览按耗时限额，MPS FP32 | 543.3 s | 171.8 | 531.6 s | 518.9 s | 63.2 s | 135 次，共 17.1 s |
| 新：预览限额 + Core ML FP16 | 426.4 s | 219.5 | 166.5 s | 424.0 s | 44.2 s | 156 次，共 13.2 s |
| 新：再把 Core ML 放进子进程（`coreml_process.py`） | 237.6 s | 394.5 | 162.5 s | 235.8 s | 33.7 s | 116 次，共 7.5 s |

- **预览限额**（`neural_analysis.LiveRefresh`）：`TrackingStage.rallies()` 每次从头重分全部轨迹，用 L0 缓存重放整场测得单次从约 30 ms 涨到约 190 ms，每 2 秒视频调用一次累计约 175 s 纯 Python CPU。现在每次重算后等待其耗时的 30 倍再重算，期间重发上一份预览；新轨迹与球桌框照常即时发送。整场墙钟 586.9 → 543.3 s（约 7%），后处理线程 274 → 63 s。最终回合由 `finish()` 一次算出，新旧回合列表逐项相同（97 个）。
- **Core ML**：前向 531.6 → 166.5 s（3.2 倍），整场 543.3 → 426.4 s。此后墙钟由解码线程决定：单独解码 + 缩放约 1.9 ms/帧，流水线里约 4.5 ms/帧，下一步应查解码线程的争用（GIL、主线程 `prepare_input` 的 float64 归一化）或按关键帧分段并行解码；本次未改。
- **Core ML 子进程**：进程内 coremltools `predict()` 与解码线程争 GIL。前 120 秒实测：模型换成同样时长的 `sleep` 时解码线程约 521 帧/秒，真跑 Core ML 只有 327；模型放到另一进程时约 440–476。现在 `backends.create_backend` 默认启动子进程：父进程把 uint8 RGB 窗口写入共享内存，子进程用同一个 `pretrained.normalize_input` 归一化、同一个 `CoreMLBackend` 推理，所以热图与进程内逐位相同（两段 120 秒片段的原始检测点逐字节相同；整场 97 个回合与 1,321 条轨迹相同；6 个标注视频重新 `eval cache --runtime coreml` 后，原始检测点与进程内 Core ML 缓存逐帧相同，MPS 与 Core ML 两套回测仍与 v17 一致）。子进程在 stdin 关闭时退出；父进程被强杀时子进程退出、共享内存由 resource tracker 回收（已实测）。`RALLYCUT_COREML_INPROCESS=1` 可回到进程内；子进程启动失败时自动退回进程内。
- 合计同一场比赛 586.9 → 237.6 s（-60%）。DJI HEVC 片段（0044 前 120 秒）只从 149 提到 169 帧/秒：HEVC 软件解码本身约 211 帧/秒，已是瓶颈。桌面版此前实际记录为 749 s（含声音、指纹与界面开销），新版桌面整场未实测。

### 为什么没有用 Rust（2026-11 评估）

剩下的耗时都在已经是原生代码的库里：FFmpeg 解码（H.264 1080p 约 1.4 ms/帧，HEVC 约 4.7 ms/帧，已多线程）、OpenCV 缩放（0.45 ms/帧）、Core ML 前向。逐帧 Python 胶水（切镜监视 0.13 ms/帧、跟踪 `observe` 整场 0.2 s）占比很小；实时预览的二次方开销已经按耗时限额解决。用 Rust 重写这些部分不会让 FFmpeg / Core ML 更快，反而要给 macOS universal、Windows 和 skill 各编一份原生扩展，并维护第二份算法。真正的收益来自让原生调用不互相等待（子进程）。以后若要再提速，方向是 HEVC 硬件解码（颜色转换与 OpenCV 不同，需完整回测）或按关键帧分段并行（切镜 / 跟踪状态跨段衔接需要设计），与语言无关。

Core ML 是否等价，以全部 6 个标注视频的新鲜推理为准（`just eval cache --runtime torch` 与 `--runtime coreml` 各一次，再 `eval run [--backend coreml] --compare v17 --gate`）：

- 两个后端的打分与 v17 完全相同：244 / 3 / 11，F1 0.972，每个视频各项为 +0。
- 检测层面不是逐位一致：各视频 0.04–0.10% 的帧检出点数不同，已匹配点最大偏移约 2 px（fzd 有一处 20.6 px）。
- 回合候选：0043、he 完全相同；其余视频 1–4 个候选边界移动，多数 ≤0.2 s，fzd 有一个起点提前 4.8 s（39:54，标注范围外）、0044 有一个移动 1.0 s（17:04，范围外）。标注范围内没有任何变化。
- 结论：Apple silicon 桌面版默认使用通过校验的本机 Core ML 包；它是 FP16 数值模式，不宣称与 MPS 逐位相同，标注范围外的结果仍需人工复核。

## 这次交付

- 素材栏明确标为“素材 29.97 fps”，不再让它看起来像分析速度。
- 任务进度显示最近 / 平均画面处理 FPS、已完成分析帧数；另有**任务均速**，把指纹校验、音轨提取、加载和校准也算进墙钟。
- 完成记录保留 `processing_fps`、`analysis_fps`、分阶段耗时、解码器身份。旧项目缺字段时显示“未记录”或根据已有合法计时计算，不编造实时数据。
- 先仿射缩放 BGR，再在 512×288 上转 RGB。随机图、不同纵横比/4K/奇数尺寸及真实短片的输入和默认 FP32 检测输出均已验证一致。
- VideoToolbox **仅为显式实验选项**；默认仍为 OpenCV。不会把软件回退谎报成硬解。
- 桌面 worker 现在按源码 digest 隔离目录并原子安装，避免开发版/旧独立版互相覆盖 Python 文件。

## FPS 口径

| 名称 | 分子 | 分母 |
|---|---|---|
| 素材 FPS | 原片帧数 | 原片时间；只是 ffprobe 元数据 |
| 最近画面 FPS | 两次采样之间完成后处理的分析帧数 | 实际单调时钟间隔 |
| 平均画面 FPS | 完成解码/预处理/推理/后处理的分析帧数 | 画面流水线墙钟；含首批 GPU 开销，不含模型加载/校准/提音轨 |
| 分析平均 | 完成的分析帧数 | Python 核心流程墙钟；含加载、校准、声音融合，不含 Go 指纹校验及外部提音轨 |
| 任务均速 | 当前完成的分析帧数 | 后台任务启动后的墙钟；包含准备与进度存盘开销 |

跳过重复帧、末尾不完整三帧窗口不算已完成分析帧。空检测帧仍然计数。命中缓存时没有新的推理统计，不能用缓存读取时间伪造超高模型 FPS。取消/完成后冻结最后统计，不继续显示一个跳动的“当前 FPS”。阶段时间有重叠，不能相加当总耗时。

## 剩余时间与首屏读数

`预计还需` 由进度（`timestamp/duration*0.94`）与任务墙钟线性外推，含准备阶段；进度低于 2% 或任务不到 15 秒时不显示，避免两帧样本给出离谱时间。格式只到分钟（`约 55 分钟` / `约 1 小时 20 分钟`），不承诺秒级精度。

第一个采样发生在模型加载之后、只有 1 帧，直接显示会变成“0.1 FPS”并让慢机器看起来卡死。因此 `已处理 < 20 帧` 或流水线不足 5 秒时，速度显示为“统计中…”，不显示最近 FPS 与均速。Windows CPU 推理（尤其 ARM 虚拟机里的 x64 程序）本来就比 Apple 芯片慢一个数量级，界面只陈述实测值，不美化。

性能字段随原有 JSONL progress 发送，不额外产生事件/项目 fsync；缺失字段的旧 worker 协议仍兼容。

## 默认预处理：有局部收益，不声称大幅提速

1080p 的 BGR→RGB 从 1920×1080 改到 512×288，颜色转换像素量约缩小 14 倍，但解码没变，整体不是 14 倍。原仿射采样网格、插值和 RGB 归一化不变。

交替微基准（单线程 OpenCV，同 10 帧，300 次/轮）：

| 次序 | 原路径 | 新路径 |
|---|---:|---:|
| 第一轮 | 0.496 ms/帧 | 0.479 ms/帧 |
| 反向复测 | 0.491 ms/帧 | 0.476 ms/帧 |

端到端短样本受解码/温度/后台任务影响，没有稳定额外加速，不将此次小改包装成新的倍数提升。默认 FP32 两段对照的坐标、热图分数、保留轨迹和回合均与冻结基线一致；这只是输出一致性，不是人工真值准确率。

## VideoToolbox 实验与决策

可复现脚本：

```bash
uv pip install --python .venv/bin/python -r vision/requirements-decode.txt
.venv/bin/python scripts/benchmark_decode.py \
  --video /path/to/first.mp4 --video /path/to/second.mp4 \
  --output /tmp/rallycut-decoder-ab
```

对照 OpenCV、PyAV 软件解码及 PyAV VideoToolbox。硬解使用 `allow_software_fallback=False` 并核验 `codec_context.is_hwaccel`、`videotoolbox_vld` surface；使用真实 PTS / time_base，绝不拿帧号除以 30。当前旋转输入未验证，实验模式拒绝并提示用默认 OpenCV。

脚本为隔离解码影响复用同一份球桌校准；**应比较 `pipeline_timings.wall_seconds` / `processing_fps`，不能把脚本中复用校准后的核心计时当完整桌面任务用时**。音轨提取不在实验计时中。

| 实际 HEVC 样本 | OpenCV 画面 FPS | VideoToolbox 画面 FPS |
|---|---:|---:|
| 约 10 秒，第一轮 | 147.38 | 157.67 |
| 约 30 秒，第一轮 | 145.86 | 184.46 |
| 约 10 秒，最终复测 | 142.46 | 135.27 |
| 约 30 秒，最终复测 | 151.43 | 144.78 |

第一轮有收益，复测未稳定重现，不能宣传硬解固定提升。软件 PyAV 的 30 秒样本反而只有约 78–85 FPS，证明“换库”不等于变快。

质量检查：两条解码路径帧数一致，PTS 最大误差约 `7.1e-15s`；但 PyAV 与 OpenCV 使用不同 FFmpeg/色彩转换，抽样 BGR 像素平均绝对差约 0.077–0.166（0–255 尺度）。两段分别有 5 / 7 个已评分帧的检测数量变化，匹配点最大偏差约 2.05 / 3.86 个原始像素，轨迹均有变化，10 秒片段回合边界也有变化。没有独立标注，不能据此断言变好或变坏。

**结论：保留 OpenCV 默认；VideoToolbox 显式 opt-in，标记实验/需复核。** 不把硬件识别、RGB 近似和 FPS 提升混为一谈，不改变默认 FP32 精度与完整时序。

## CLI / skill 使用

```bash
# 默认，稳定的已验证输入语义
.venv/bin/python vision/headless.py analyze --input /path/match.mp4 --output /path/result.json

# 显式实验（macOS + 可选 PyAV）
.venv/bin/python vision/headless.py analyze --input /path/match.mp4 \
  --output /path/result-hw.json --decoder videotoolbox

# 独立 skill
python3 "$SKILL_DIR/scripts/rallycut.py" setup --with-decoder
python3 "$SKILL_DIR/scripts/rallycut.py" analyze --input /path/match.mp4 \
  --output /path/result-hw.json --decoder videotoolbox
```

结果中必须有 `decoder: videotoolbox` / `hardware_decode: true` 才能称为已启用硬解。失败时明确报错，用户可去掉选项重试默认 OpenCV，不静默换成软件却仍标硬件。可选 PyAV 不影响默认 doctor/安装，不随 skill 打包二进制依赖或权重。原片只读、不上传、不生成有损代理。

完整原始测试数据留在本机 `/tmp/rallycut-throughput/`，仓库中的 `docs/reports/throughput.json` 只保留脱敏摘要。短样本不能保证整场速度；本次未重跑整段 25 分钟比赛。
