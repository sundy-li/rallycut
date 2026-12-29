# 许可证核验清单

各端统一使用维护者自训的 RallyBall S1617，网络定义在 `vision/rallyball_net.py`。权重不进入 Git 和 skill 包，由 GitHub Release `model-rallyball-s1617` 提供下载；同一 Release 也提供已核对的 `RallyBall-S1617.onnx` 和 `rallyball-s1617.mlpackage.zip`，前者供安卓 APK 和 Windows 安装包内置，后者供 macOS 内置。第三方 BlurBall 的代码、权重和下载镜像已移除。

## 模型内置策略

各平台按单个模型打包前的权重文件大小判断：**32 MB 以内（含 32 MB，即 32,000,000 字节）优先内置**，安装后即可离线使用；超过 32 MB 的模型优先按需下载或本地导入。

内置前须确认该版本及格式允许随应用分发，并记录来源、许可、文件大小和 SHA-256。体积达标不替代许可核验。

### Desktop GUI

桌面 GUI 内置已核对的 Core ML 包（`models/rallyball-coreml.json`，约 0.5 MB）。维护者已确认该模型可随桌面安装包分享。`scripts/install-desktop-model.sh` 按三个文件的大小和 SHA-256 写入 `RallyCut.app`，首次启动复制到数据目录，不联网下载模型。

### Android offline trial

安卓端只使用自训的 RallyBall S1617（`models/rallyball-onnx.json`，1,049,912 字节，由 `scripts/export_rallyball_onnx.py` 从 `rallyball-s1617.pth` 导出）。维护者已确认该模型可随安卓 APK 分享。正式安卓包 `scripts/build-android-trial.sh` 按清单的大小和 SHA-256 核对后内置，不提供在线下载模型的 APK。

训练来源记录：S1617 的训练谱系包含 OpenTTGames 标注（[OSAI](https://lab.osai.ai/)，CC BY-NC-SA 4.0，非商用）、用户自有录像，以及 BlurBall 教师标签。商用或正式发布前需复核 OpenTTGames 的非商用条款。

## 组件核验

| 组件 | 当前状态 | 发布前要求 |
| --- | --- | --- |
| RallyBall S1617 网络与权重 | 维护者自训；`rallyball-s1617.pth` 1,104,323 字节，固定 SHA-256 | 训练数据含 OpenTTGames（非商用）与 BlurBall 教师标签，商用前复核 |
| TrackNet | 未引入 | 若选择，单独核对代码、权重和训练数据许可 |
| PyTorch 2.8.0 / 2.2.2（Intel Mac） | 用户确认后下载到应用 venv；未捆绑 wheel | 核对 BSD-style 及 wheel 的第三方动态库 notices；若打包不得只看顶层许可 |
| ONNX Runtime 1.22.0 DirectML（Windows x64） | 随 Windows 安装包分发 `onnxruntime.dll` 与 `onnxruntime_providers_shared.dll`，固定 SHA-256 见 `scripts/windows-onnxruntime.json` | MIT；`LICENSE` 与 `ThirdPartyNotices.txt` 随包放在 `notices/` |
| DirectML 1.15.4（Windows x64） | 随 Windows 安装包分发 `DirectML.dll`，固定 SHA-256 见同一清单 | Microsoft DirectML 许可允许随使用机器学习工具的 Windows 应用再分发；`LICENSE.txt` 与 `ThirdPartyNotices.txt` 放在 `notices/` |
| Visual C++ CRT（Windows x64） | 取自 Visual Studio redist 目录，与引擎同目录放置 | app-local 分发条件记录在 `notices/visual-cpp-redist.txt` |
| RallyBall S1617 ONNX | Windows 安装包与安卓 APK 共用 `RallyBall-S1617.onnx` | 维护者批准随安装包内置；商用限制同上方权重 |
| Wails v2 | 依赖已锁定 | 核对其 MIT 及 Go 间接依赖的 notices |
| React / Vite / TypeScript / lucide-react | 依赖已锁定 | 以 lockfile 的实际版本生成第三方清单 |
| golang.org/x/image v0.41.0 | 依赖已锁定（BSD-3-Clause，Go 项目）；用于导出叠加的字体光栅化 | 发布时附带其 LICENSE |
| 系统中文字体（STHeiti / Hiragino / 宋体） | 运行时读取用户系统字体渲染“回合 NN”，不复制、不打包 | 不随应用分发字体文件；成片内嵌少量字形的使用需按字体许可确认 |
| Rust 视频引擎的 FFmpeg 动态库 | [FFmpeg 8.0.1](https://ffmpeg.org/releases/ffmpeg-8.0.1.tar.xz)，SHA-256 `05ee0b03119b45c0bdb4df654b96802e909e0a752f72e4fe3794f487229e5a41` | 单独构建，禁用 GPL、nonfree 和自动发现，动态链接 LGPL 2.1+ 的 avcodec/avformat/avutil/swscale。对应源码、许可证和构建脚本随 macOS `Contents/Resources/Native`、Windows runtime `engine` 提供；可替换兼容库，macOS 替换后需重新签名。此项与下列音频/导出命令行工具不同。 |
| FFmpeg / FFprobe | 优先复用本机版本；缺失时用户确认后下载 eugeneware/ffmpeg-static b6.1.1 对应平台构建，固定体积 / SHA-256，保存 `.LICENSE` 与构建来源 `.README` | 第三方平台构建不等于 FFmpeg 官方二进制；构建选项决定 LGPL / GPL 等义务。当前使用 libx264，自动下载不免除来源、许可与专利审查；macOS 不捆绑，Windows 安装包随附该构建及 `.LICENSE`、`.README` |
| Python | 优先复用兼容本机解释器；缺失时通过 uv 下载独立 CPython 3.12.12 至应用目录 | 核对 python-build-standalone、PSF 及所带动态库 notices，不能只看解释器顶层许可；未捆绑到应用包 |
| uv 0.9.5 | 用户确认后下载平台可执行文件，固定 release / 体积 / SHA-256；仅用于应用目录中的 Python 准备，不注册系统 Python、不改全局 PATH | 保留 MIT / Apache-2.0 来源与许可引用（https://github.com/astral-sh/uv/tree/0.9.5）；更新版本时重新核对 |
| OpenCV / opencv-python-headless | 固定为 4.11.0.86；使用 wheel，未复制上游源码 | 核查 OpenCV Apache-2.0 及 wheel 中 FFmpeg / 第三方库 notices，打包前不能只看 Python 包许可 |
| NumPy | Apple Silicon / Windows 固定 2.2.6；Intel Mac 为 1.26.4，以兼容该平台最后的 PyTorch wheel | 核查 BSD-3-Clause 及 wheel 内动态库的分发 notices |
| 比赛视频 | 用户已提供 DJI 原片用于本地开发检查 | 收集素材授权、隐私与肖像权，不把私有原片提交 Git |

项目自身尚未指定对外发布许可证；添加公共 LICENSE 前需项目所有者确认。此文档不构成法律意见。
