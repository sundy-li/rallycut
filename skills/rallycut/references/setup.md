# 环境准备与故障处理

## 安装位置

本 skill 的已打包目录包含 `assets/runtime`，不依赖 RallyCut 仓库。将完整目录放入 agent 支持的 skills 目录即可，例如 `~/.agents/skills/rallycut/`；其他 agent 采用其自己的 skills 路径。`.skill` 文件是 ZIP，可用支持该格式的安装器，或先解压再放置完整目录。不要只复制 SKILL.md。

仓库维护者用 `just skill` 生成 `build/skills/rallycut/` 和同目录 `.skill` 包。仓库里的 `skills/rallycut/` 是源模板，不含重复生成的运行时。

## 依赖

`plan` / `export` / `brief`（二次剪辑与导出）只需系统 Python 3 和 FFmpeg / FFprobe：它们运行随包的 `assets/bin/<系统>-<CPU>/rallycut-cli`（macOS arm64 / x86_64、Linux x86_64 / arm64、Windows x64），每次执行前校验 SHA-256。`from-project` 转换已有已验证项目只需系统 Python 3 和 FFprobe。两者都无须 uv / PyTorch / 本地权重。

`analyze` 运行随包的 Rust 引擎，不运行 Python 推理，也不需要 PyTorch / OpenCV 运行时。当前只有 macOS 的 Rust 引擎带 Core ML 前向，因此独立 `analyze` 仅支持 macOS Apple Silicon；其他平台请在 RallyCut 桌面版分析后导出项目文件，再走 `from-project` / `plan` / `export` / `brief`。

macOS 新视频分析首次需要显式准备：

- 引导命令使用系统 Python 3；`uv` 准备隔离的 Python 3.12 环境。
- `uv` 仅在显式 `setup` 时使用；安装说明：https://docs.astral.sh/uv/ 。
- FFmpeg（含 FFprobe），例如 macOS `brew install ffmpeg uv`；不要未经授权执行系统级安装。
- `setup` 在缓存 venv 中安装固定版本的 NumPy、OpenCV-headless、PyTorch 与 coremltools（`requirements-model.txt` / `requirements-coreml.txt`），仅用于**一次性**把权重转换为 Core ML 包并做严格校验。
- `setup --download-model` 从项目 GitHub Release（优先国内加速节点）下载约 1 MB 的 RallyBall S1617 权重并校验 SHA-256，写入 `models/weights/rallyball-s1617.pth`；随后调用 `coreml_model.py convert` 在本机派生 `models/rallyball-s1617.mlpackage`；转换完成后分析不再依赖这些 Python 依赖。安装过程不上传视频。
- `doctor` / `analyze` 不联网，不自动安装依赖或下载模型。

默认缓存位于 macOS `~/Library/Caches/rallycut/`，其他系统 `$XDG_CACHE_HOME/rallycut/` 或 `~/.cache/rallycut/`。运行时按随包源码摘要隔离：模型 venv 位于 `runtimes/<源码摘要前 16 位>/venv/`，模型与权重位于 `models/`。更新 skill 后可再次显式 `setup`，准备新版本环境。

## 显式环境变量

- `RALLYCUT_SKILL_HOME`：缓存根目录。
- `RALLYCUT_SKILL_PYTHON`：直接使用一个已有的 Python 可执行文件执行 `setup` 的模型转换，须安装 `requirements-model.txt` 与 `requirements-coreml.txt`；不会自动发现本机 RallyCut 仓库。
- `RALLYCUT_MODEL_PATH`：最终模型路径（macOS 为 `.mlpackage`，其他平台为 `.onnx`），默认缓存 `models/rallyball-s1617.mlpackage`；不用于覆盖权重文件。
- `RALLYCUT_FFMPEG` / `RALLYCUT_FFPROBE`：可执行文件路径。
- `RALLYCUT_ORT_LIBRARY`：仅在随包引擎需要外部 ONNX Runtime 时指定其动态库路径。

只有用户显式要求复用现有环境时才设这些变量。普通安装不需要它们。

## 失败处理

- **未准备运行时**：显式执行 `setup --download-model`；不要改写 manifest 或跳过校验。`doctor` 只读，不创建缓存、不自动安装。
- **缺模型 / 校验失败**：检查 `RALLYCUT_MODEL_PATH`，或显式重新运行 `setup --download-model`。`.mlpackage` 必须包含 `Manifest.json`、`Data/com.apple.CoreML/model.mlmodel`、`Data/com.apple.CoreML/weights/weight.bin`，缺一不可；已有校验失败文件不会自动替换，先报告，不擅自删除。
- **转换失败**：错误会明确返回，不会静默回退到其他推理方式；检查 `uv`、Python 3.12、网络和缓存目录权限后重试。
- **未定位球桌**：是合法结果，默认不前置搜索。保留检测/轨迹与候选 JSON，无桌时只降级桌框及几何死球规则。Rust 独立模式不判断触网或出界，不得把全画面矩形当作桌面，也不能无证据声称触网或出界。
- **Python 时代选项已移除**：Rust 引擎只有一套经过验证的配置（FFmpeg 解码、batch=4、有界流水线、热点过滤与球桌范围筛选），不再接受 `--device` / `--precision` / `--batch-size` / `--no-pipeline` / `--table-mode` / `--decoder` 等旧开关；传入会明确报错。
- **时间戳非单调 / 提前 EOF / 源视频变化**：不输出残缺结果；先核查文件完整性，不按固定 FPS 伪造时间轴。
- **项目复用失败**：原视频必须存在且指纹一致；只支持 RallyBall S1617 分析的项目，更早模型的项目需重新 `analyze`，不能改模型名来通过。
- **结果路径已存在**：`analyze` / `from-project` 的 JSON 换新路径，没有覆盖开关；`export` 的 MP4 换新路径，或在用户明确要求替换旧成片时加 `--overwrite`。

退出码：0 成功；1 运行 / 依赖 / 校验失败；2 参数错误；130 取消。进度写 stderr，完成摘要 / 结果 JSON 写 stdout。

## 许可边界

包内没有模型权重，由 `setup --download-model` 单独下载。权重为 RallyCut 维护者自训，训练数据包含 OpenTTGames（CC BY-NC-SA 4.0，非商用），不宣称可商用。不得在未经用户同意时将视频发送到任何远程推理服务。
