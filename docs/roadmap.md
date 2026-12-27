# Roadmap

## Bootstrap

- [x] Create a public project structure
- [x] Add a native macOS shell
- [x] Import APK files into an isolated application directory
- [x] Add unit tests for APK artifact validation
- [x] Document the runtime seam

## Milestone 1

- [x] Add the Rust workspace
- [x] Read APK ZIP metadata without executing app code
- [x] Show package name, version, ABI, and requested permissions
- [x] Define the host-to-runtime message protocol

## Milestone 2

- [x] Start an inspection-only runtime process session
- [x] Read a simple DEX class and load its launch Activity entry metadata
- [x] Simulate one Activity lifecycle through the runtime session
- [x] Interpret a minimal DEX entry method and create a basic View model
- [x] Render the basic View model in a resizable macOS window

## Milestone 3

- [x] Run a bounded Application startup sequence and share in-memory preferences across Activity redirects
- [x] Render the first frame of the SDK-built Java Views and Kotlin Compose samples
- [ ] Support general Android resources and multiple Activities
- [x] Check packaged ELF variants, direct library dependencies and JNI export names after a blocked launch
- [x] Interpret self-contained ARM64 JNI integer functions on launch and click
- [x] Support managed JNI strings, typed function-table calls and local reference lifetimes in a standalone NDK fixture
- [ ] Expand JNI to support selected `arm64-v8a` native libraries
- [ ] Add app storage, clipboard, keyboard, mouse, and network
- [x] Record verified APK results in the [compatibility matrix](compatibility-matrix.md)
- [x] Dispatch registered Java button clicks into the APK and refresh the owning window
- [x] Refresh a Material 3 Button and Text after a Kotlin callback changes Activity-owned MutableState
- [x] Support positional `remember`, scalar keys and removal of conditional state
- [ ] Support explicit movable groups and `rememberSaveable` across Activity recreation

## Explicit non-goals for the first release

- Full Android system emulation
- Google Play Store redistribution
- DRM or Play Integrity bypass
- Guaranteed compatibility with banking apps, anti-cheat games, or apps requiring device hardware
