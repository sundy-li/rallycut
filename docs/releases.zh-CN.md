# 本版更新

中文 · [English](releases.en.md)

## v0.1.0-alpha.6 · 桌面改用 Rust 本地分析，安卓正式包内置模型

[下载本版](https://github.com/sundy-li/rallycut/releases/tag/v0.1.0-alpha.6)

- 桌面和 skill 分析改为本机 Rust 引擎。Apple Silicon 使用本机转换并校验后的 Core ML 模型，不再走 Python 分析 worker。
- 安卓只发布一个正式 APK：`RallyCut-0.1.0-alpha.6-android-arm64.apk`。RallyBall S1617 已内置，首次启动自动准备模型，不联网下载模型，也不再提供在线下载模型的安卓包。
- 安卓与桌面共用同一套工作台界面。修复识别后预览失败、球桌四点标记后保存／重标／取消无法点击，以及部分变更接口返回状态不完整的问题。
- 球检测继续对整帧推理，不依赖先找到球桌。没有可信几何时不会编造出界或触网。

### 当前限制

- **自动分析目前只在 Apple Silicon Mac 和本版安卓 APK 上接通。** Windows x64、Windows 11 ARM 模拟和 Intel Mac 仍提供安装包，可导入、预览和导出已有项目，但不能完成本版本机模型分析。不要把 Windows 准备页或安装器内的 Python 环境当成分析已可用。
- 自动识别的回合仍需人工复核。安装包未正式签名或经 Apple 公证。

### 下载与升级

| 用途 | Release 附件 |
| --- | --- |
| macOS（Apple Silicon 分析；Intel 见上方限制） | `RallyCut-0.1.0-alpha.6-macos-universal.zip` |
| Windows x64（推荐，分析尚未接通） | `RallyCut-0.1.0-alpha.6-windows-amd64-setup.exe` |
| Windows x64 免安装 | `RallyCut-0.1.0-alpha.6-windows-amd64.exe` 和 `RallyCut-runtime-windows-amd64.zip` 放在同一目录 |
| Android arm64（内置模型） | `RallyCut-0.1.0-alpha.6-android-arm64.apk`，校验值在 `SHA256SUMS-android.txt` |
| Agent skill | `rallycut-skill-0.1.0-alpha.6.skill`，校验值在 `SHA256SUMS-macos.txt` |

升级前退出旧应用、备份项目，无需删除用户数据。Windows 包不是原生 ARM64。安卓需允许安装该来源的应用；覆盖安装旧试用版前先确认签名一致。

[安装指南](getting-started.zh-CN.md) · [常见问题](faq.zh-CN.md)
