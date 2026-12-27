# DroidNest Runtime Status

This is a historical snapshot. See the [current APK compatibility matrix](../compatibility-matrix.md) for the Kotlin sample, the updated Airhand launch path and the Application initialization boundary.

This document records the current implementation boundary and local verification for the `droidnest-compatible-apk-runtime` branch.

## Repository state

- Branch `droidnest-compatible-apk-runtime`
- Baseline before this document `3bec772`
- The working tree was clean before documentation changes
- The branch is pushed to `origin`

## Implemented capabilities

### macOS host

- Finder and Dock `.apk` open association
- Drag and drop APK import
- Persistent installed-app catalog under Application Support
- Package-name and source-digest deduplication
- Menu bar installed-app list
- Independent Activity window and runtime session per installed artifact
- Bundled Rust runtime helper in packaged app bundles
- SwiftUI rendering for Text, Button, Image, Column, Row, Scroll, Spacer, diagnostic, and layout nodes

### Rust runtime

- APK ZIP and compiled AndroidManifest inspection
- Launcher Activity resolution and bounded Activity redirect chain
- DEX metadata, method prototypes, parameter types and code item loading
- Bounded interpreter with common move, const, branch, invoke, field placeholder, object, View, and switch instructions
- Structured diagnostic errors with first unsupported operation
- Resource table string/layout lookup
- Compiled XML layout inflation
- `wrapContent`, `matchParent`, bounded dp dimensions and real AXML `TYPE_DIMENSION` decoding
- Per-session clipboard and per-artifact storage services
- Storage traversal and symlink escape protection
- Keyboard, click and clipboard request/ack protocol

## Airhand 1.0.3 verification

APK path

```text
/Users/shenzhihao/project/work/like-desk/src/airhand/android/app/build/outputs/apk/release/Airhand-1.0.3-release.apk
```

Observed package `app.likedesk.pro.test` version `1.0.3` with DEX version `037` and ABIs `arm64-v8a`, `x86_64`.

- Launcher Activity `app.airhand.android.ui.MainActivity`
- Active Activity `app.airhand.android.ui.tv.TvActivity`
- Lifecycle `created → started → resumed → paused → stopped → destroyed`
- View result `diagnostic`
- Current first blocking operation `LM/p->f0`
- Runtime error events `0`
- Temporary verifier directory removed `true`
- No Android system image, emulator, Play Store, or Google Play Services used

The Compose path has progressed through `setContent`, `LU/b->m`, `invoke-interface`, state collections, instance fields, iterator helpers, and several Compose runtime helpers. Column, Row and Button extraction remains gated because the Composer state machine is not yet reconstructed.

## Verification performed

```bash
cd runtime
cargo test
cargo clippy --all-targets --all-features -- -D warnings
cargo build --release

cd ../macOS
swift build
swift test

cd ..
./scripts/verify-real-apk.sh /absolute/path/to/Airhand-1.0.3-release.apk
```

The package script was also validated with a temporary app bundle. The bundle contained the `.apk` document declaration and an executable bundled runtime helper.

## Cleanup record

- Removed the unregistered duplicate `droidnest-visual-fixture.apk` copy from Application Support.
- Retained the catalog-registered visual fixture because it is reusable for future host and renderer checks.
- Removed temporary probe files, temporary bundles, logs, and verifier directories.
- No DroidNest runtime process remained after verification.
- Retained `runtime/target` and `macOS/.build` because they are reusable build caches and are not task-only artifacts.

## Next implementation stages

1. Trace `LM/p->f0` and its Composer state transitions with method and register context.
2. Add only verified Composer primitive signatures for Column and Row.
3. Identify the Button lambda path and extract its label only when the argument shape is proven.
4. Add synthetic interpreter integration fixtures for `setContent → lambda → Column/Row/Text/Button`.
5. Re-run Airhand and require a rendered View result before changing the compatibility matrix status.
6. Keep real unsupported paths as structured diagnostics and avoid claiming arbitrary APK compatibility until a wider matrix passes.

## Remaining limitations

- Full ART execution and Multi-dex are unsupported.
- Composer snapshot/recomposition is unsupported.
- APK input acknowledgements currently report transport acceptance with `handled:false`.
- Real macOS GUI keyboard focus and global Launch Services behavior remain outside automated verification.
- Resource dimension references and non-dp density conversion remain incomplete.
