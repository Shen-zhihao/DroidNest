# Architecture

## Product seam

The public seam is an installed Android application represented as a macOS application entry. The host should not need to know how an Android Activity is rendered. The runtime should not need to know how a Dock icon or macOS menu is presented.

## Host

The SwiftUI and AppKit host owns application lifecycle, windows, menus, file associations, drag and drop, macOS permissions, Dock integration, and accessibility. It communicates with the runtime through a small typed interface.

## Runtime

The Rust runtime owns APK inspection, package identity, installation state, process lifecycle, Android API adapters, native library loading, and compatibility diagnostics. The first runtime implementation targets Apple Silicon and `arm64-v8a`.

The first host-to-runtime seam is a process boundary: the macOS host runs `droidnest-runtime inspect <apk-path>` for import and `droidnest-runtime session <apk-path>` for the initial lifecycle session. The session reads `classes.dex`, resolves the launch Activity, interprets a small entry-method subset, builds a serializable View tree, and exchanges lifecycle and View events through the JSON envelopes described in [runtime-protocol.md](runtime-protocol.md). The host renders that tree in a native macOS window. Package inspection and the supported DEX path are bounded by explicit runtime errors rather than raw diagnostics.

## Rendering

Android surfaces will be exposed through a rendering adapter. The initial macOS adapter is expected to use Skia backed by Metal. The interface should carry pixel surfaces, damage regions, input events, and frame timing without exposing AppKit types to the runtime.

## Services

System services will be introduced by capability. The first services are package metadata, app storage, lifecycle, input, clipboard, and network. Camera, sensors, notifications, DRM, Play Services, and device integrity require separate compatibility decisions.

## Why the UI is native

A Rust GUI toolkit can produce a small binary, but the main cost of this project is the Android compatibility layer. Native macOS UI avoids shipping a second window and accessibility abstraction while giving the application correct system behaviour. Rust remains the right place for the deep runtime modules where portability and deterministic tests matter.
