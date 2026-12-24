# Roadmap

## Bootstrap

- [x] Create a public project structure
- [x] Add a native macOS shell
- [x] Import APK files into an isolated application directory
- [x] Add unit tests for APK artifact validation
- [x] Document the runtime seam

## Milestone 1

- [ ] Add the Rust workspace
- [ ] Read APK ZIP metadata without executing app code
- [ ] Show package name, version, ABI, and requested permissions
- [ ] Define the host-to-runtime message protocol

## Milestone 2

- [ ] Start a minimal Android runtime process
- [ ] Load a simple DEX application
- [ ] Implement one Activity and basic View rendering
- [ ] Render a surface in a resizable macOS window

## Milestone 3

- [ ] Support Android resources and multiple Activities
- [ ] Add JNI and selected `arm64-v8a` native libraries
- [ ] Add app storage, clipboard, keyboard, mouse, and network
- [ ] Publish an application compatibility matrix

## Explicit non-goals for the first release

- Full Android system emulation
- Google Play Store redistribution
- DRM or Play Integrity bypass
- Guaranteed compatibility with banking apps, anti-cheat games, or apps requiring device hardware
