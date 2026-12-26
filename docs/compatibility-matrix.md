# APK Compatibility Matrix

This matrix records observed local verification. A green package inspection does not imply DEX execution, View rendering, input, storage, network, audio, or background compatibility.

| APK | Package / version | DEX | Launch Activity | Lifecycle | View result | Input | Storage / network | Status |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Airhand 1.0.3 | `app.likedesk.pro.test` / `1.0.3` | `037`, single `classes.dex` | `app.airhand.android.ui.tv.TvActivity` after launcher redirect | `created → started → resumed → paused → stopped → destroyed` | Compose compatibility diagnostic View, first reported operation `LW/q;->s` | Unverified | Unverified | Package and runtime session verified |

## Current verified behavior

- Manifest package name, version, ABI and permissions are read without modifying the source APK.
- The launcher Activity can redirect to another Activity through a bounded `Intent.startActivity` chain.
- Basic DEX instructions, standard View placeholders, resources, compiled layout inflation and the macOS Activity window are covered by local tests.
- Airhand reaches a real target Activity and emits a View event. Its Compose layout tree remains outside the supported bridge.
- Keyboard, clipboard and per-session storage protocol behavior is covered by Rust and Swift tests. Airhand service behavior remains unverified because its current execution stops at the Compose boundary.
- `scripts/verify-real-apk.sh` fails on runtime error events and reports `viewKind`, `diagnosticView`, `renderedView`, `firstUnsupportedOperation` and cleanup through a temporary storage root.

## Verification command

```bash
./scripts/verify-real-apk.sh /absolute/path/to/app.apk
```

The command prints package metadata, lifecycle states, View events, stable errors and cleanup status. It reads the input APK and removes its temporary output after the run.

## Unverified capabilities

- Arbitrary APKs and split APK containers
- Complete ART execution and Multi-dex
- Android resources beyond the supported string/layout subset
- Jetpack Compose layout tree reconstruction
- Touch, Airhand keyboard/clipboard/storage behavior, network, audio, camera and background services
