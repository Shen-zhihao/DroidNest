# DroidNest runtime

This crate is the platform-independent runtime core for DroidNest. It parses APK archives and compiled `AndroidManifest.xml` files, and exposes them to the macOS host through the `droidnest-runtime` CLI. The crate has no dependency on AppKit, SwiftUI, or macOS window types.

## Usage

```bash
cargo run -- inspect /path/to/app.apk
cargo run -- session /path/to/app.apk
```

Inspection prints one JSON response envelope to stdout and never executes APK code:

```json
{"ok":true,"data":{"packageName":"com.example.app","versionCode":42,"versionName":"1.2.3","abis":["arm64-v8a"],"permissions":["android.permission.INTERNET"]}}
```

Exit codes are `0` for success, `1` for inspection failures, and `2` for invalid arguments. The full envelope, error codes, field semantics, and host discovery rules are documented in [docs/runtime-protocol.md](../docs/runtime-protocol.md).

The inspector reads ZIP central-directory names and `AndroidManifest.xml` only. It parses Android binary XML (UTF-8 and UTF-16 string pools, resource maps, elements, and typed attributes) and caps manifest reads at 8 MiB. It does not extract files, load DEX code, or resolve `resources.arsc`.

The `session` command uses the same read-only inspection, prints a `ready` event, and keeps the process alive. Send `{"command":"shutdown"}` followed by a newline to stop it. When the APK has a launchable Activity and a supported launcher DEX, the session reads its entry method and builds the supported basic View tree.

When the APK has a launchable Activity and a supported launcher DEX, the session reads the DEX header, class definitions, method tables, and code items for the launch class. The minimal interpreter supports register moves including `move-object/from16`, constant and type instructions, static field placeholders, object allocation and casts, range and non-range invokes, simple branches, return instructions, and a bounded `Intent.startActivity` redirect chain. Its View bridge creates Text, Button, Image, Column, Row, Scroll, and Spacer nodes, appends children through `ViewGroup.addView`, and assigns the root through `Activity.setContentView`. `start_activity` emits `created`, a View snapshot, `started`, and `resumed`, while `stop_activity` emits `paused`, `stopped`, and `destroyed`.

## Modules

- `src/apk.rs` opens the APK, collects native ABIs from `lib/<abi>/*.so`, reads the manifest entry, and builds `ApkInfo`.
- `src/axml.rs` validates and parses the binary XML chunk format.
- `src/manifest.rs` extracts package name, version name, version code, requested permissions, and a launchable Activity.
- `src/dex.rs` reads the DEX header, string/type/method tables, class data, and code items.
- `src/activity.rs` resolves a launchable Activity, loads its class metadata, and owns the minimal lifecycle state machine.
- `src/interpreter.rs` executes the supported DEX instruction subset and calls the basic View bridge.
- `src/interpreter/composition.rs` binds content callbacks and Compose operations to the initial View tree. See the [APK matrix](../docs/compatibility-matrix.md) for the Kotlin sample.
- `src/view.rs` defines the serializable basic View model.
- `src/protocol.rs` defines the JSON response and session event envelopes.
- `src/main.rs` implements the `droidnest-runtime` CLI.

The runtime workstream will grow in this order.

1. APK archive and binary manifest inspection (complete)
2. Package identity and ABI selection (complete for inspection)
3. Android process lifecycle
4. ART and libcore integration
5. Framework service adapters
6. Surface rendering and input translation
