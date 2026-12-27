# APK Compatibility Matrix

The verifier checks the runtime's JSON output. The macOS column records separate host checks. Both APKs below completed the simulated Activity lifecycle, emitted no error events, exited normally and passed temporary directory cleanup.

| APK | Package / version | Launcher and active Activity | DEX | Runtime View | macOS |
| --- | --- | --- | --- | --- | --- |
| [Compose sample](../samples/compose) | `dev.droidnest.sample` / `1.0` | `dev.droidnest.sample.MainActivity` | `037`, launcher in `classes3.dex` in the tested build | Column with title, Spacer and Row containing text and a labeled Button | Swift import, runtime session and offscreen ActivityWindowView checked at 420 × 560 points |
| Airhand release | `app.likedesk.pro.test` / `1.0.3` | `app.airhand.android.ui.MainActivity` | `037`, `classes.dex` | Diagnostic during theme setup | App interface unavailable |

## What the two runs demonstrate

- The Kotlin sample uses the Compose compiler and Material 3. Its inline layout calls yield 20 dp padding, 12 dp column spacing, a 4 dp spacer and 8 dp row spacing. The button label comes from its content callback. Click dispatch into the APK remains unsupported.
- Airhand now stays in MainActivity under the desktop profile. The interpreter uses the device check's returned boolean. A separate interpreter test starts `app.airhand.android.ui.tv.TvActivity` directly. Both paths enter the captured content lambda and stop in `LE1/g;->b` (FdProductTheme) at PC 141, opcode `0x62`. Reading `Lapp/airhand/android/AirhandApp;->m` needs the Application instance normally initialized in `Application.onCreate`. No login screen or application services were verified.
- The former `LM/p;->f0` execution limit occurred in a descending loop. A regression test now exercises the signed decrement and a separate infinite loop still trips the limit. The initial composition bridge handles a restricted restart protocol without running a full slot table or recomposition engine.
- The tested sample declares ABIs `arm64-v8a`, `armeabi-v7a`, `x86_64` and `x86`. Airhand declares `arm64-v8a` and `x86_64`. The runtime does not load native libraries.

## Reproduce

From the repository root, build the sample with a local Android SDK (platform 35), Gradle 8.11.1 and JDK 21. Its source and Gradle configuration are tracked. APKs, caches and signing material stay outside version control.

```bash
gradle --no-daemon -p samples/compose assembleDebug
export DROIDNEST_COMPOSE_APK="$PWD/samples/compose/build/outputs/apk/debug/sample-debug.apk"
export DROIDNEST_AIRHAND_APK=/absolute/path/to/Airhand-1.0.3-release.apk
cargo test --manifest-path runtime/Cargo.toml -- --include-ignored
python3 -B scripts/test_verify_real_apk.py
./scripts/verify-real-apk.sh "$DROIDNEST_COMPOSE_APK"
./scripts/verify-real-apk.sh "$DROIDNEST_AIRHAND_APK"
```

Use `cargo test --manifest-path runtime/Cargo.toml` for self-contained tests. The explicitly ignored tests require local APKs. The verifier builds a fresh temporary release helper unless `DROIDNEST_RUNTIME_PATH` points to the exact executable to test. The JSON records the input path, identities, ordered states, View and cleanup. `viewKind: diagnostic` can pass the lifecycle check. A standalone Spacer yields `viewKind: layoutOnly`. Require `viewKind: rendered` and check the expected controls for a View acceptance test.

## Limits

There is no general cross-DEX linking, ART, split APK loading, Android system image or full Compose state engine. Per-session clipboard, storage and input transport tests do not establish in-app interaction. Finder defaults, keyboard focus, network, audio, camera and background behavior were outside these runs.
