# 处理 FPS、预处理优化与 VideoToolbox A/B

## 优化日志（新到旧，每项与代码同一提交）

统一微测：M5 Max，默认 demo 前 120 帧，Core ML 子进程，先依次对前 4/1/2/3/6/7 个窗口取热图哈希，再循环 10 批完整输入，每轮 30 批、5 轮取 FPS 中位数。只计 `predict_heatmaps`，不代表整片速度。下方历史回放不适用于新源码，L0 需重建。

以后每项实测记录：基线提交与路径、素材和区间、硬件及参数、计时边界、旧值 → 新值、绝对差和百分比、等价性检查、是否采用。吞吐提升 = 新/旧 − 1；耗时节省 = 1 − 新/旧。无可比历史数据时同轮重测参考路径；不能比较则说明原因，不跨阶段累加收益。`git log --oneline -- docs/throughput.md` 可定位对应实验提交。

### 18 Rust 独立取峰（基线 `b1fc4e2`）

M5 Max，`cargo build --manifest-path engine/Cargo.toml --release --locked --bin peaks` 后运行 `.venv/bin/python scripts/benchmark_peaks.py "$VIDEO"`。每片前 120 帧，10 个满批；同一 Core ML 输出，Python `BlurBallDetector.peaks` → Rust 八邻域，计取峰到有序坐标，不含传输、模型及解码。单轮短微测，不外推整片。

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

基于 `c32f429`，复用三个通道的连续 uint8 缓冲。`.venv/bin/python scripts/benchmark_rust.py --video "$VIDEO" --threads 16 --workers 4 --chw`，另加 `--fraction 1/5`，分别追加 `--audit` 与 `BlurBallDetector.prepare_frame` 的连续化输出比较。M5 Max，`0041` 前 4,394 / 8,788 帧哈希全部一致，PTS 偏差 <1 µs。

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

## 可复用的 BlurBall 基准（M5 Max，macOS 26.6）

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
