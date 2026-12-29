# Release notes

[中文](releases.zh-CN.md) · English

## v0.1.0-alpha.8 · Windows gets GPU analysis in a single installer

[Download this release](https://github.com/sundy-li/rallycut/releases/tag/v0.1.0-alpha.8)

- Windows x64 now analyses locally with the Rust engine and DirectML on the GPU, falling back to the CPU when no usable GPU is available. A single installer carries the engine, model and video tools. The portable EXE and runtime ZIP are gone.
- The desktop GUI bundles RallyBall S1617, the same way as the official Android APK. On Apple Silicon, first launch copies the verified Core ML package into the private data folder. The app does not download the model or ask the user to convert it.
- Android ships as a single official APK: `RallyCut-0.1.0-alpha.8-android-arm64.apk`. RallyBall S1617 is built in, first launch prepares the model locally, and there is no online model download.
- Desktop and skill analysis still run the local Rust engine. The skill still prepares the model separately; weights are not packed into the skill archive.
- Ball detection still runs on the full frame and does not require finding the table first. Without trustworthy geometry the app does not invent out or net events.

### Current limits

- Automatic analysis works on Apple Silicon Macs, Windows x64 and the Android APK. Windows prefers DirectML GPU inference and falls back to the CPU when no usable GPU is available. Emulated Windows 11 on ARM has not been tested on a real machine.
- Intel Macs can still install the app but cannot run local model analysis yet.
- Review automatically detected rallies before exporting. Installers are not publisher-signed or Apple-notarized.

### Downloads and upgrades

| Use | Release asset |
| --- | --- |
| macOS (Apple Silicon analysis; Intel see the limits above) | `RallyCut-0.1.0-alpha.8-macos-universal.zip` |
| Windows x64 (model built in) | `RallyCut-0.1.0-alpha.8-windows-amd64-setup.exe`, listed in `SHA256SUMS-windows.txt` |
| Android arm64 (model built in) | `RallyCut-0.1.0-alpha.8-android-arm64.apk`, listed in `SHA256SUMS-android.txt` |
| Agent skill | `rallycut-skill-0.1.0-alpha.8.skill`, listed in `SHA256SUMS-macos.txt` |

Quit the old app and back up projects before upgrading. There is no need to delete user data. The Windows build is not native ARM64. Android requires allowing installs from this source; confirm the signing key before replacing an earlier trial APK.

[Installation guide](getting-started.en.md) · [FAQ](faq.en.md)
