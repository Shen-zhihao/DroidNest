# DroidNest

DroidNest is an open-source compatibility layer for running selected Android APKs as individual macOS applications.

The long-term goal is a Coherence-like experience. An Android app should launch from Finder, Dock, or Spotlight in its own resizable Mac window, without exposing an Android desktop or asking the user to operate a full virtual machine.

## Current status

This repository is at the **Bootstrap** stage. It contains a native macOS shell, APK import flow, core data types, tests, and runtime design documents. It does not run arbitrary Android APKs yet.

The project deliberately separates the host interface from the Android runtime.

- **SwiftUI and AppKit** provide native macOS windows, menus, file import, Dock integration, accessibility, and application lifecycle.
- **Rust** will provide the APK package layer, Android runtime adapters, compatibility shims, and testable platform-independent logic.
- **Metal and Skia** are the planned rendering seam for Android surfaces.

This split keeps the host application lightweight by using macOS frameworks that are already present on the system. It also keeps the future runtime core suitable for reuse outside the macOS shell.

## Build the prototype

Requirements are macOS 14 or newer, Xcode 16 or newer, and Swift 6 or newer.

```bash
cd macOS
swift build
swift test
swift run DroidNest
```

The prototype can import APK files into its private application data directory. Launching an imported item currently reports that the Android runtime is still under development.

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
runtime/     Rust runtime workstream and design notes
docs/        Architecture, compatibility, and security notes
```

## Security

APK files are executable content. DroidNest will use a separate macOS container for each installed app and will not grant broad file access by default. Do not install APKs from sources you do not trust.

See [SECURITY.md](SECURITY.md) for reporting security issues.

## License

DroidNest is released under the Apache License 2.0. Third-party source and binary components keep their own licenses. The project does not bundle Google Play Services or the Google Play Store.
