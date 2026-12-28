# DroidNest

[![DroidNest](brand/github/banner.png)](brand/README.md)

DroidNest is a source-available compatibility layer for running selected Android APKs as individual macOS applications.

The long-term goal is a Coherence-like experience. An Android app should launch from Finder, Dock, or Spotlight in its own resizable Mac window, without exposing an Android desktop or asking the user to operate a full virtual machine.

## Current status

DroidNest imports selected APKs, renders basic Android interfaces and dispatches supported button clicks to the APK. Its Rust interpreter reads the manifest and the DEX containing the launcher. It runs a limited Android Application startup sequence and follows Activity redirects. The macOS host displays the resulting View tree in an independent window.

The [Kotlin Compose sample](samples/compose/) shows a preference value read during `Application.onCreate`. The [Java Views sample](samples/views/) reads shared application state through an Activity context and displays a TextView and Button. The [NDK counter](samples/jni/) calls two static JNI integer functions from a bundled Android library. The [JNI strings sample](samples/strings/) passes Unicode through the Android JNI function table and checks object identity. All four samples respond to native button clicks in macOS offscreen windows. The Kotlin example uses `remember`, a Boolean key and a conditional details panel. The Java example updates a TextView through an OnClickListener.

The optional [local Android engine](engine/README.md) has been tested with one original Airhand 1.0.3 APK. Double-clicking the APK in Finder installed it and opened its Compose login page in a native Mac window. Form validation, keyboard input, language changes and reopening the same window worked. Account sign-in, live device connections and remote control remain unverified. The lightweight Rust interpreter still reports the original native library limitation for that APK. See the [compatibility matrix](docs/compatibility-matrix.md) for the exact build and verification steps.

The local engine uses dex2jar, Robolectric and unidbg in isolated processes. It runs without an Android system image or an Android OS virtual machine. The engine translates ARM64 instructions in software. It needs no AVD or emulator desktop. The experimental path is restricted to the reviewed APK digest.

Only `.apk` files are accepted in this milestone. Split and bundle containers (`.apks`, `.apkm`, `.xapk`) are recognized by the runtime package-kind primitive but are not inspectable yet.

The project deliberately separates the host interface from the Android runtime.

- **SwiftUI and AppKit** provide native macOS windows, menus, file import, Dock integration, accessibility, and application lifecycle.
- **Rust** provides the APK package layer, Android runtime adapters, compatibility shims, and testable platform-independent logic.
- **Metal and Skia** are the planned rendering seam for Android surfaces.

This split keeps the host application lightweight by using macOS frameworks that are already present on the system. It also keeps the future runtime core suitable for reuse outside the macOS shell.

## Build the prototype

Requirements are macOS 14 or newer, Xcode 16 or newer (Swift 6), and Rust 1.88 or newer with Cargo.

### Full local installer

On Apple Silicon with JDK 21 and Gradle 8.11.1, run this from the repository root.

```sh
./build.sh
```

The script finds Gradle in the local wrapper cache or on PATH. It writes `DroidNest.dmg` to the repository root and prints its path. A successful build replaces the previous image after verification. Nothing is installed or launched. To install manually, open the DMG and drag DroidNest to Applications.

### Development builds

Build and test the Rust runtime first:

```bash
cd runtime
cargo build --release
cargo test
```

Then build, test, and run the macOS app:

```bash
cd macOS
swift build
swift test
swift run DroidNest
```

The packaging script builds both Release executables and assembles a local app bundle with APK file association. It refuses to overwrite an existing bundle.

```bash
./scripts/package-macos-app.sh
open dist/DroidNest.app
```

For Airhand, use the full local installer above. After installing, choose **DroidNest → 设为 APK 默认打开方式…** to associate APKs with it. The full bundle includes its own trimmed Java runtime. It starts offline. Changing network access in the Activity toolbar restarts the session and discards input. Use only an authorized test account. This development build is intended for local validation. No APK, system image or distributable runtime binaries are checked in.

When macOS routes an APK to DroidNest, the host imports it and requests an Activity window. Reopening the same APK requests its existing window and keeps the running session alive. When automatically opening a replacement APK, DroidNest starts it before retiring the old copy. A failed startup or diagnostic screen leaves the previous version installed. The app keeps imported APKs in `~/Library/Application Support/DroidNest/`, restores the catalog on launch, and exposes the installed applications through its menu bar item.

`swift run DroidNest` finds `runtime/target/release/droidnest-runtime` or `runtime/target/debug/droidnest-runtime` relative to the executable or current directory and prefers the newer build. A packaged app only trusts `Contents/Helpers/droidnest-runtime` inside its own bundle. The environment override is for development outside an app bundle. See [docs/runtime-protocol.md](docs/runtime-protocol.md) for the host-to-runtime protocol.

The prototype copies imported APK files into its private application data directory and displays the inspected package metadata. The “启动运行时” action starts the helper, locates the launch Activity in the APK, interprets the supported `onCreate` path, and opens an Android Activity window with the generated basic View. The same view can stop the session. General DEX execution, Android layout inflation, and native surface rendering remain under development.

## Design direction

```text
APK file
  -> package inspection and installation
  -> DEX and native library loading
  -> Android framework compatibility layer
  -> Android surface rendering
  -> native macOS application window
```

The first runtime target is Apple Silicon and `arm64-v8a` APKs. Google Play Services, Play Store, DRM, device integrity, camera, Bluetooth, location, and push notifications are intentionally outside the first milestone.

## Repository layout

```text
macOS/       Native macOS shell and Swift package
runtime/     Rust runtime crate, APK inspector, and CLI
engine/      Optional Android framework and ARM64 execution worker
docs/        Architecture, compatibility, and security notes
scripts/     Local app packaging helpers
```

## Agent discovery

- [AGENTS.md](AGENTS.md) gives coding agents the project map, commands, protocol boundaries, and validation rules.
- [llms.txt](llms.txt) is a compact machine-readable index for repository-aware assistants.
- [docs/runtime-protocol.md](docs/runtime-protocol.md) is the authoritative host-to-runtime contract.

## Security

APK files are executable content. DroidNest will use a separate macOS container for each installed app and will not grant broad file access by default. Do not install APKs from sources you do not trust.

See [SECURITY.md](SECURITY.md) for reporting security issues.

See [docs/compatibility-matrix.md](docs/compatibility-matrix.md) for real APK validation boundaries and [scripts/verify-real-apk.sh](scripts/verify-real-apk.sh) for repeatable checks.

## License

DroidNest is released under the custom **MIT + NO CLAUDE License (MITNC-1.0)** in [LICENSE](LICENSE). The license grants MIT-style permissions to ordinary users and excludes Anthropic, Claude, Claude Code, and the other Excluded Parties defined in Section 2.

MITNC-1.0 is source-available and is not the standard MIT License or an OSI-approved open-source license. Independent users may use the Work with their own tools or services for their own non-Anthropic purposes under Section 2(c). Third-party source and binary components keep their original licenses. The project does not bundle Google Play Services or the Google Play Store.
