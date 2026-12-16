# 许可证核验清单

已引入固定提交的 BlurBall 网络定义（MIT、保留 notices），并按用户请求从官方来源下载权重用于本地实测。权重未进入 Git / Go embed / 应用包；维护者决定在 GitHub Release `model-blurball-v1` 原样提供下载镜像（见下表），官方独立权重再分发条款仍待确认，不能把源码 MIT 当作所有权重 / 数据都已获得商用和分发许可。

## 模型内置策略

各平台按单个模型打包前的权重文件大小判断：**32 MB 以内（含 32 MB，即 32,000,000 字节）优先内置**，安装后即可离线使用；超过 32 MB 的模型优先按需下载或本地导入。

内置前须确认该版本及格式允许随应用分发，并记录来源、许可、文件大小和 SHA-256。体积达标不替代许可核验。当前 `BlurBall.onnx`（5,318,183 字节）符合体积条件，但派生模型的捆绑许可尚未确认，暂不内置。

## 组件核验

| 组件 | 当前状态 | 发布前要求 |
| --- | --- | --- |
| BlurBall 源码 | 已固定 `2f0f5496f7ba4b5b1a36790749935121b2ce972d`，MIT；原始网络未改动 | 保留 `vision/vendor/blurball` 内 MIT / Microsoft / HRNet notices；核对最终发布包 |
| BlurBall 官方 `blurball_best` 权重 | 已本地下载，固定 SHA-256；官方目录未提供单独权重许可 | 不捆绑进应用 / skill / Git；维护者批准在 Release `model-blurball-v1` 原样镜像供首次下载（注明来源、论文与 SHA-256，作者要求即移除）；商用或捆绑分发仍需向作者确认 |
| TrackNet | 未引入 | 若选择，单独核对代码、权重和训练数据许可 |
| PyTorch 2.8.0 / 2.2.2（Intel Mac） | 用户确认后下载到应用 venv；未捆绑 wheel | 核对 BSD-style 及 wheel 的第三方动态库 notices；若打包不得只看顶层许可 |
| Wails v2 | 依赖已锁定 | 核对其 MIT 及 Go 间接依赖的 notices |
| React / Vite / TypeScript / lucide-react | 依赖已锁定 | 以 lockfile 的实际版本生成第三方清单 |
| golang.org/x/image v0.41.0 | 依赖已锁定（BSD-3-Clause，Go 项目）；用于导出叠加的字体光栅化 | 发布时附带其 LICENSE |
| 系统中文字体（STHeiti / Hiragino / 宋体） | 运行时读取用户系统字体渲染“回合 NN”，不复制、不打包 | 不随应用分发字体文件；成片内嵌少量字形的使用需按字体许可确认 |
| Rust 视频引擎的 FFmpeg 动态库 | [FFmpeg 8.0.1](https://ffmpeg.org/releases/ffmpeg-8.0.1.tar.xz)，SHA-256 `05ee0b03119b45c0bdb4df654b96802e909e0a752f72e4fe3794f487229e5a41` | 单独构建，禁用 GPL、nonfree 和自动发现，动态链接 LGPL 2.1+ 的 avcodec/avformat/avutil/swscale。对应源码、许可证和构建脚本随 macOS `Contents/Resources/Native`、Windows runtime `engine` 提供；可替换兼容库，macOS 替换后需重新签名。此项与下列音频/导出命令行工具不同。 |
| FFmpeg / FFprobe | 优先复用本机版本；缺失时用户确认后下载 eugeneware/ffmpeg-static b6.1.1 对应平台构建，固定体积 / SHA-256，保存 `.LICENSE` 与构建来源 `.README` | 第三方平台构建不等于 FFmpeg 官方二进制；构建选项决定 LGPL / GPL 等义务。当前使用 libx264，自动下载不免除来源、许可与专利审查；不随安装包捆绑 |
| Python | 优先复用兼容本机解释器；缺失时通过 uv 下载独立 CPython 3.12.12 至应用目录 | 核对 python-build-standalone、PSF 及所带动态库 notices，不能只看解释器顶层许可；未捆绑到应用包 |
| uv 0.9.5 | 用户确认后下载平台可执行文件，固定 release / 体积 / SHA-256；仅用于应用目录中的 Python 准备，不注册系统 Python、不改全局 PATH | 保留 MIT / Apache-2.0 来源与许可引用（https://github.com/astral-sh/uv/tree/0.9.5）；更新版本时重新核对 |
| OpenCV / opencv-python-headless | 固定为 4.11.0.86；使用 wheel，未复制上游源码 | 核查 OpenCV Apache-2.0 及 wheel 中 FFmpeg / 第三方库 notices，打包前不能只看 Python 包许可 |
| NumPy | Apple Silicon / Windows 固定 2.2.6；Intel Mac 为 1.26.4，以兼容该平台最后的 PyTorch wheel | 核查 BSD-3-Clause 及 wheel 内动态库的分发 notices |
| 比赛视频 | 用户已提供 DJI 原片用于本地开发检查 | 收集素材授权、隐私与肖像权，不把私有原片提交 Git |

项目自身尚未指定对外发布许可证；添加公共 LICENSE 前需项目所有者确认。此文档不构成法律意见。
