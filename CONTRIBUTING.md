# Contributing to DroidNest

## Before opening a pull request

- Explain the user-visible behaviour or runtime capability being changed.
- Keep host UI, APK handling, and runtime implementation in separate modules.
- Add a focused test for new parsing or lifecycle behaviour.
- Run `swift test` from `macOS`.
- Run the relevant Rust tests from `runtime` once the Rust crate is active.
- Do not include APK files, build output, secrets, or generated Xcode state.

## Compatibility reports

When reporting an application result, include the APK architecture, Android API level requested by the app, macOS version, Mac model, and whether the result covers installation, launch, rendering, input, storage, network, audio, or background work.
