# DroidNest runtime

This crate is the first Rust seam for DroidNest. It intentionally starts with small, deterministic package primitives. The host application can use these primitives through a future FFI layer without depending on a Rust GUI toolkit.

The runtime workstream will grow in this order.

1. APK archive and binary manifest inspection
2. Package identity and ABI selection
3. Android process lifecycle
4. ART and libcore integration
5. Framework service adapters
6. Surface rendering and input translation

The crate must remain independent of AppKit, SwiftUI, and macOS window types.
