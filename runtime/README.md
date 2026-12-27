# DroidNest runtime

This crate is the platform-independent runtime core for DroidNest. It parses APK archives and compiled `AndroidManifest.xml` files, and exposes them to the macOS host through the `droidnest-runtime` CLI. The crate has no dependency on AppKit, SwiftUI, or macOS window types.

The optional [development engine](../engine/README.md) is selected by the
packaged helper for a single verified Airhand build. A CLI built with
Cargo alone retains the bounded interpreter and its original negative
launch test. See [the session protocol](../docs/runtime-protocol.md#experimental-arm64-worker)
for the frame transport and per-launch permissions.

## Usage

```bash
cargo run -- inspect /path/to/app.apk
cargo run -- session /path/to/app.apk
cargo run -- session /path/to/app.apk --native-report
```

Inspection prints one JSON response envelope to stdout and never executes APK code:

```json
{"ok":true,"data":{"packageName":"com.example.app","versionCode":42,"versionName":"1.2.3","abis":["arm64-v8a"],"permissions":["android.permission.INTERNET"]}}
```

Exit codes are `0` for success, `1` for inspection failures, and `2` for invalid arguments. The full envelope, error codes, field semantics, and host discovery rules are documented in [docs/runtime-protocol.md](../docs/runtime-protocol.md).

The inspector reads ZIP central-directory names and `AndroidManifest.xml` only. It parses Android binary XML (UTF-8 and UTF-16 string pools, resource maps, elements, and typed attributes) and caps manifest reads at 8 MiB. It does not extract files, load DEX code, or resolve `resources.arsc`.

The `session` command inspects the APK, loads the launcher's DEX and emits `ready`. Send `{"command":"start_activity"}` to execute the supported Application and Activity startup sequence. The helper emits `created`, a View snapshot, `started` and `resumed` on success. An Application failure emits a structured `error.startup` before any Activity event. Send `{"command":"shutdown"}` followed by a newline to end the session.

Use `ActivitySession::start` to keep the guest heap available for button callbacks and `ActivitySession::click` to obtain a refreshed View. Use `launch_apk` for a single snapshot from a launch with Application initialization, shared state and bounded redirects. The lower-level `interpret_activity_on_create` functions run an Activity in isolation for focused tests. See the [APK compatibility matrix](../docs/compatibility-matrix.md) for runnable Java Views and Kotlin Compose samples and the current native library boundary.

To use the bounded JNI subset from Rust, open the archive with `SessionApk::open` and pass `&package.activity` and `&mut package.native_probe` to `ActivitySession::start_with_probe`. The DEX-only entry points do not hold library bytes. See [bounded JNI integer calls](../docs/runtime-protocol.md#bounded-jni-integer-calls).

## Modules

- `src/apk.rs` opens the APK, collects native ABIs from `lib/<abi>/*.so`, reads the manifest entry, and builds `ApkInfo`.
- `src/axml.rs` validates and parses the binary XML chunk format.
- `src/manifest.rs` extracts package name, version name, version code, requested permissions, the Application class and a launchable Activity.
- `src/dex.rs` reads the DEX header, string/type/method tables, class data, and code items.
- `src/activity.rs` resolves a launchable Activity, loads its class metadata, and owns the minimal lifecycle state machine.
- `src/interpreter.rs` executes the supported DEX instruction subset and calls the basic View bridge.
- `src/interpreter/application.rs` initializes one Application, its context and in-memory preference files before the first Activity.
- `src/interpreter/widgets.rs` preserves View identity and dispatches Android click listeners.
- `src/interpreter/composition.rs` binds content callbacks and supports a limited state-driven refresh after a Kotlin button callback. See the [APK matrix](../docs/compatibility-matrix.md) for the Kotlin sample.
- `src/view.rs` defines the serializable basic View model.
- `src/native/leaf.rs` checks standalone ARM64 exports and `src/native/arithmetic.rs` interprets the supported integer instructions.
- `src/native/strings.rs` interprets a restricted set of JNI table calls. `src/native/strings/env.rs` owns [local references and string buffers](../docs/runtime-protocol.md#managed-jni-strings).
- `src/native.rs` adds optional read-only ELF and JNI diagnostics for blocked library requests during Application or Activity startup. The local macOS bundle includes the [elf crate license](third-party/elf-LICENSE-MIT).
- `src/protocol.rs` defines the JSON response and session event envelopes.
- `src/main.rs` implements the `droidnest-runtime` CLI.

The runtime workstream will grow in this order.

1. APK archive and binary manifest inspection (complete)
2. Package identity and ABI selection (complete for inspection)
3. Android process lifecycle
4. ART and libcore integration
5. Framework service adapters
6. Surface rendering and input translation
