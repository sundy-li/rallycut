# Release notes

[中文](releases.zh-CN.md) · English

## v0.1.0-alpha.7 · Desktop GUI ships with the model built in

[Download this release](https://github.com/sundy-li/rallycut/releases/tag/v0.1.0-alpha.7)

- The desktop GUI now bundles RallyBall S1617, the same way as the official Android APK. On Apple Silicon, first launch copies the verified Core ML package into the private data folder. The app does not download the model or ask the user to convert it.
- Android ships as a single official APK: `RallyCut-0.1.0-alpha.7-android-arm64.apk`. RallyBall S1617 is built in, first launch prepares the model locally, and there is no online model download.
- Desktop and skill analysis still run the local Rust engine. The skill still prepares the model separately; weights are not packed into the skill archive.
- Ball detection still runs on the full frame and does not require finding the table first. Without trustworthy geometry the app does not invent out or net events.

### Current limits

- **Automatic analysis is currently wired up only on Apple Silicon Macs and this Android APK.** Windows x64, Windows 11 on ARM under emulation, and Intel Macs still receive installers and can import, preview and export existing projects, but they cannot run this version's local model analysis. Do not treat the Windows setup page or the bundled Python runtime as proof that analysis works.
- Review automatically detected rallies before exporting. Installers are not publisher-signed or Apple-notarized.

### Downloads and upgrades

| Use | Release asset |
| --- | --- |
| macOS (Apple Silicon analysis; Intel see the limits above) | `RallyCut-0.1.0-alpha.7-macos-universal.zip` |
| Windows x64 (recommended; analysis not yet available) | `RallyCut-0.1.0-alpha.7-windows-amd64-setup.exe` |
| Windows x64 portable | Put `RallyCut-0.1.0-alpha.7-windows-amd64.exe` and `RallyCut-runtime-windows-amd64.zip` in the same folder |
| Android arm64 (model built in) | `RallyCut-0.1.0-alpha.7-android-arm64.apk`, listed in `SHA256SUMS-android.txt` |
| Agent skill | `rallycut-skill-0.1.0-alpha.7.skill`, listed in `SHA256SUMS-macos.txt` |

Quit the old app and back up projects before upgrading. There is no need to delete user data. The Windows build is not native ARM64. Android requires allowing installs from this source; confirm the signing key before replacing an earlier trial APK.

[Installation guide](getting-started.en.md) · [FAQ](faq.en.md)
