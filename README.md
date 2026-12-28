<p align="center">
  <img src="brand/github/banner.png" alt="DroidNest" width="800">
</p>

<p align="center">
  <strong>Open selected Android APKs in native macOS windows.</strong><br>
  Apple Silicon · No Android system image or AVD required
</p>

<p align="center">
  <a href="README.zh-CN.md">简体中文</a> ·
  <a href="#quick-start">Quick start</a> ·
  <a href="docs/compatibility-matrix.md">Compatibility</a> ·
  <a href="docs/roadmap.md">Roadmap</a> ·
  <a href="LICENSE">MITNC-1.0</a>
</p>

<p align="center">
  <a href="https://github.com/Shen-zhihao/DroidNest/actions/workflows/ci.yml"><img src="https://github.com/Shen-zhihao/DroidNest/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI on main"></a>
</p>

DroidNest is an experimental Android compatibility layer for macOS. Drag a trusted APK into DroidNest or double-click it in Finder. Supported apps open in separate, resizable windows. Reopen an installed app from the menu bar, or double-click the same APK to return to its running session.

**Compatibility is limited.** Four sample apps and the login screen of one unmodified Airhand build have been verified. General APK support, authenticated sign-in and remote control are still in development.

## Quick start

Build locally on an Apple Silicon Mac with macOS 14+, Xcode 16+ (Swift 6), Rust 1.88+ with Cargo, JDK 21 with `jlink`, and Gradle 8.11.1. The first build needs internet access to fetch dependencies.

```sh
git clone https://github.com/Shen-zhihao/DroidNest.git
cd DroidNest
./build.sh
```

The script builds the full local engine, verifies **`DroidNest.dmg`** and prints its path. It replaces the previous image in the project root only after verification. Installation is manual.

1. Open `DroidNest.dmg` and drag **DroidNest** to **Applications**.
2. Launch DroidNest. Drag in a single `.apk` file to import and launch it.
3. To enable double-clicking APKs in Finder, choose **DroidNest → 设为 APK 默认打开方式…** in the menu bar. This changes the default handler for all `.apk` files.

The installer includes a trimmed Java runtime. The build script looks for Gradle 8.11.1 in the wrapper cache, then checks `PATH`. Set `GRADLE` to an executable path to override discovery.

## What runs today

| APK | Execution path | Verified behavior |
| --- | --- | --- |
| [Java Views](samples/views/) | Rust | Button clicks toggle the title and button label |
| [Kotlin Compose](samples/compose/) | Rust | Material 3 buttons, `remember` state and conditional content |
| [JNI counter](samples/jni/) | Rust | Two buttons update a counter through ARM64 native code |
| [JNI strings](samples/strings/) | Rust | Unicode text and UTF-16 and modified UTF-8 length checks |
| Airhand 1.0.3 | Full local engine | Finder launch, original Compose login form, numeric input, language switching, offline signature verification and controller startup/shutdown |

The full build keeps the Rust path for other APKs. Its JVM worker accepts only the [verified SHA-256 of Airhand 1.0.3](docs/compatibility-matrix.md). A matching version number alone is insufficient. Split packages, Google Play Services and the Play Store are unsupported.

**Privacy and storage.** Use trusted APKs. Installed copies and the catalog are stored in `~/Library/Application Support/DroidNest/`. The Airhand worker starts offline. Choose HTTPS for outbound TCP 443, or Restricted Relay for TCP 443 plus a single APK-defined UDP 4433 endpoint. Both require a confirmed restart. The original controller reached the live relay authentication gate. Account login and remote desktop operation still require verification. Closing the window discards the worker's keys and preferences. Use a dedicated test account.

## Try a sample

With Android SDK Platform 35 installed and Gradle on `PATH`, build the [Java Views example](samples/views/) from the repository root.

```sh
gradle --no-daemon -p samples/views assembleDebug
./scripts/verify-real-apk.sh samples/views/build/outputs/apk/debug/views-debug.apk
```

Look for `"viewKind": "rendered"` and `"lifecycleComplete": true` in the report. Open the same APK in DroidNest and click **Continue**. The title should change to **Ready** and the button to **Back**.

## Development

The [SwiftUI and AppKit host](macOS/) manages windows, file associations and input. The [Rust runtime](runtime/README.md) inspects APKs, runs a bounded DEX interpreter and supervises sessions. The [optional worker](engine/README.md) combines dex2jar, Robolectric and unidbg to run the pinned APK's Android code and translate ARM64 instructions in software.

For a lightweight development build, use the following commands from the repository root. This path needs neither JDK nor Gradle.

```sh
cargo test --locked --manifest-path runtime/Cargo.toml
cargo build --release --locked --manifest-path runtime/Cargo.toml
swift test --package-path macOS
swift run --package-path macOS DroidNest
```

To package just the lightweight app, run `./scripts/package-macos-app.sh`. It creates `dist/DroidNest.app` and refuses to overwrite an existing bundle.

[Architecture](docs/architecture.md) · [Runtime protocol](docs/runtime-protocol.md) · [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md) · [Agent guide](AGENTS.md) · [llms.txt](llms.txt) · [Brand assets](brand/README.md)

## License

DroidNest is source-available under the custom [MIT + NO CLAUDE License (MITNC-1.0)](LICENSE). Section 2 excludes Anthropic, Claude, Claude Code and other defined parties. This license differs from standard MIT and is not OSI-approved. Third-party components retain their own licenses. The full engine bundle is intended for local development pending redistribution review.
