# Contributing to DroidNest

Start with [AGENTS.md](AGENTS.md) for the project map and validation boundaries. [llms.txt](llms.txt) provides a compact repository index for code agents.

## Before opening a pull request

- Explain the user-visible behaviour or runtime capability being changed.
- Keep host UI, APK handling, and runtime implementation in separate modules.
- Add a focused test for new parsing or lifecycle behaviour.
- Build the Rust runtime (`cargo build` from `runtime`) before running the macOS app.
- Run `swift test` from `macOS`.
- Run `cargo fmt --check` and `cargo test` from `runtime`.
- Do not include APK files, build output, secrets, or generated Xcode state.

## Compatibility reports

When reporting an application result, include the APK architecture, Android API level requested by the app, macOS version, Mac model, and whether the result covers installation, launch, rendering, input, storage, network, audio, or background work.
