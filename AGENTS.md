# DroidNest agent guide

This file is a project-level guide for coding agents working in DroidNest.

## Project map

- `macOS/` contains the SwiftUI and AppKit host application.
- `macOS/Sources/DroidNestCore/` contains APK import, runtime discovery, JSON protocol decoding, and session lifecycle management.
- `runtime/` contains the platform-independent Rust runtime and the `droidnest-runtime` CLI.
- `runtime/src/dex.rs` reads DEX metadata and selected code items.
- `runtime/src/interpreter.rs` executes the deliberately small supported instruction subset.
- `runtime/src/view.rs` defines the serializable basic View model.
- `runtime/src/activity.rs` resolves the launch Activity and owns the lifecycle state machine.
- `docs/runtime-protocol.md` is the authoritative host-to-runtime protocol reference.

## Development commands

```bash
cd runtime
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release

cd ../macOS
swift test
swift build
```

`swift run DroidNest` locates the runtime helper from `DROIDNEST_RUNTIME_PATH`, the app bundle, or the development `runtime/target` directory.

To assemble a local app bundle with Finder APK association and the helper embedded in `Contents/Helpers`, run `./scripts/package-macos-app.sh`. The script refuses to overwrite an existing output bundle.

## Runtime protocol

The host uses `droidnest-runtime inspect <apk-path>` for read-only package inspection and `droidnest-runtime session <apk-path>` for the runtime session. The session emits `ready`, Activity lifecycle, View snapshot, error, and `stopped` events as documented in `docs/runtime-protocol.md`.

The current DEX interpreter supports a bounded subset of register moves, constants, type operations, static field placeholders, range and non-range calls, simple branches, and returns. It exposes a basic Text, Button, Image, Column, Row, Scroll, and Spacer View model. Unsupported instructions or missing Android framework bridges must return a stable error event instead of being treated as successful execution.

## Validation boundaries

- Unit tests and builds do not prove compatibility with arbitrary APKs.
- Real APK checks must record the APK path, package name, version, ABI, launch Activity, first unsupported instruction, and whether rendering was reached.
- Use `./scripts/verify-real-apk.sh <apk-path>` for the standardized read-only APK session check and update `docs/compatibility-matrix.md` with the observed result.
- APKs are executable content. Use read-only inspection where possible and do not commit APKs or generated build output.
- Preserve third-party license notices. DroidNest uses the custom MITNC-1.0 license in `LICENSE`.

## Change scope

Keep host UI, APK parsing, runtime protocol, DEX interpretation, and View rendering in separate modules. Add focused tests for parser boundaries, lifecycle transitions, unsupported instructions, and protocol error propagation. Leave unrelated worktree changes intact.
