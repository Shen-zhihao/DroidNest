# APK Compatibility Matrix

Four SDK-built APKs rendered a first frame and responded to button clicks. Airhand reached its real Compose login screen through the local engine. The lightweight interpreter still stops during Application initialization. All five APKs passed signature verification with `apksigner verify`. The verifier inspected the original files read-only, the helper exited normally after shutdown and the temporary storage checks passed.

| APK | Package / version | Launcher | DEX containing Application and Activity | Session result | macOS host |
| --- | --- | --- | --- | --- | --- |
| [Kotlin Compose](../samples/compose) | `dev.droidnest.sample` / `1.0` | `dev.droidnest.sample.MainActivity` | `037`, `classes3.dex` | `rendered`, title, Spacer, Row with `Ready` and `Continue` | Verified in an offscreen Activity window |
| [Java Views](../samples/views) | `dev.droidnest.views` / `1.0` | `dev.droidnest.views.MainActivity` | `037`, `classes2.dex` | `rendered`, vertical LinearLayout with package name and `Continue` | Verified in a second offscreen Activity window |
| [NDK JNI counter](../samples/jni) | `dev.droidnest.counter` / `1.0` | `dev.droidnest.counter.MainActivity` | `037`, `classes2.dex` | `rendered`, initial value 13 and two working step buttons | File-open handler, offscreen mouse events and catalog reload verified |
| [NDK JNI strings](../samples/strings) | `dev.droidnest.strings` / `1.0` | `dev.droidnest.strings.MainActivity` | `037`, `classes2.dex` | `rendered`, seven initial JNI calls and a Unicode message | Offscreen mouse clicks, repeated open and catalog restart verified |
| Airhand release, local engine | `app.likedesk.pro.test` / `1.0.3` | `app.airhand.android.ui.MainActivity` | `037`, `classes.dex` | `rendered`, 400 × 760 login page, complete lifecycle | Finder cold start, existing window reuse, keyboard and language switch verified |
| Airhand release, lightweight | `app.likedesk.pro.test` / `1.0.3` | `app.airhand.android.ui.MainActivity` | `037`, `classes.dex` | `application_startup_failed`, no active Activity or View | Reported an unsupported Android native library and released the session |

## What ran

- The Java Views and Kotlin samples use a manifest-declared `SampleApplication` in their own package. Both completed `created → view → started → resumed → paused → stopped → destroyed` with the launcher as the active Activity and no errors or unsupported operations. The previous Compose build without a custom Application also rendered successfully.
- The Kotlin sample writes `Ready` to an in-memory preference, reads it back into the Application instance and displays that field through a Compose content callback. The measured tree has 20 dp padding, 12 dp column spacing, a 4 dp spacer and 8 dp row spacing. The button label comes from its content callback. The compiled content uses `remember { mutableStateOf(false) }` and a `remember(done)` label. Clicking `Continue` shows `Done`, `Reset` and `Details`. Clicking `Details` changes the label to `Completed` and the secondary button to `Hide`. After resetting and re-entering the branch, details start collapsed. Stale target IDs are ignored. The older Activity-owned state sample still launches.
- The Java sample reads the package name and ready flag through the Activity base context. The button label checks Application identity and the separation of the two base contexts. Two independent 420 × 560 point AppKit windows rendered through Swift import, the packaged helper and `ActivityWindowView`. AppKit mouse events sent to the Java window's SwiftUI button ran the APK's anonymous `OnClickListener`. The first click changed the title and button to `Ready` and `Back`. A second click restored the original values. The Compose session stayed unchanged. The previous Java build without a listener produced no click target.
- The JNI counter uses the default Application. Its Activity initializes `libcounter.so` and calls two overloaded static methods. The session emitted a complete lifecycle and a rendered View with `interpretedJniCalls: 1`. AppKit clicks produced `13 → 20 → 13 → 6 → -1 → 6`. Reopening the same APK kept 6. Starting a fresh session from the catalog restored 13.
- On the lightweight interpreter, Airhand SHA-256 `22322606040d817a3f4ac85c3e0d132f8dcd307e375fe67d65630e6bfbba6b6c` reached `app.airhand.android.AirhandApp.onCreate`. Its call to `Native.init` triggers `Lapp/airhand/android/core/Native;-><clinit>`. PC 9, opcode `0x71` invokes `Ljava/lang/System;->loadLibrary` for `airhand_android`. The APK contains `libairhand_android.so` for both listed ABIs. The runtime reports `native_library_unsupported` before any Activity, with `ready → error → stopped`. The helper exits 0 and the verifier exits 1 as expected for a blocked launch.
- DroidNest matched all 26 native declarations of `Lapp/airhand/android/core/Native;` to candidate JNI exports in each ABI. Neither library exports `JNI_OnLoad`. The Android NDK `llvm-readelf` tool independently confirmed both export lists and direct dependencies via a read-only pipe. Each exports `Java_app_airhand_android_core_Native_init` and declares `liblog.so`, `libdl.so`, `libm.so` and `libc.so` as dynamic dependencies. The ABI and symbol are present. Executing them requires an Android-compatible native environment and a JNI bridge. The test did not load the library.
- The separate Activity-only regression still exercises Airhand MainActivity and TvActivity up to `LE1/g;->b`, PC 141, opcode `0x62`. Those probes omit Application initialization and encounter the uninitialized `AirhandApp.m`. They provide no evidence of a working Airhand screen.
- The Compose sample declares ABIs `arm64-v8a`, `armeabi-v7a`, `x86_64` and `x86`. Airhand declares `arm64-v8a` and `x86_64`. The Java Views sample has no native ABI entries. Both NDK samples package only `arm64-v8a`. Their function bytes are input to a Rust interpreter. No library is loaded by macOS.

## Native library checks

`scripts/verify-real-apk.sh` includes the optional [native report](runtime-protocol.md#optional-native-library-report) as `nativeReport`. The report is null on all four successful samples. A temporary NDK probe based on the Java project (`dev.droidnest.views` 1.0, DEX 037, launcher `dev.droidnest.views.MainActivity`) stopped at `System.loadLibrary("probe")` before any Activity or View. For `arm64-v8a`, `armeabi-v7a`, `x86` and `x86_64` the report found `JNI_OnLoad` and three matching exports, including two overloads and a method with an underscore. All four lists agreed with `llvm-readelf`. No APKs or native binaries are distributed with this repository.

### Controlled JNI comparison

The [counter source](../samples/jni/src/main/c/counter.c) computes `3 × value + 1` on launch and `value + delta` on each click. A second build changed only the C expressions to `3 × value + 9` and `value - delta`. The manifests and both DEX files were byte-identical. With the same inputs the alternate APK returned `21 → 14 → 21 → 28 → 35 → 28`. Both builds passed 10,000 checked click requests. A third build adding `JNI_OnLoad` was rejected during `MainActivity.<clinit>` at `System.loadLibrary` before any Activity or View event. The native report identified the hook. These local variants share the sample package, launcher, ABI and version.

### String identity and lifetime

The [strings sample](../samples/strings/src/main/java/dev/droidnest/strings/MainActivity.java) checks `local(null)`, compares a JNI alias with its source by reference and verifies a new copy by both identity and `String.equals`. Its [NDK functions](../samples/strings/src/main/c/strings.c) create the window heading from an ELF literal. The collapsed message `你好 🌱` has 5 UTF-16 units and 13 modified UTF-8 bytes. The expanded `你好 🌱 DroidNest` has 15 and 23. The macOS window displayed the counts on one line at 360 × 480 points.

A second build kept the manifest and both DEX files identical and changed only the C title and length calls. The displayed title changed from `JNI · Strings` to `NDK · Strings` and the two counts swapped. Additional local variants exercised an embedded NUL, an input-dependent prefix, a deleted local handle, an unsupported JNI entry and a split surrogate pair. The last three stopped before Activity creation. The split pair returned `invalid_jni_call` at `MainActivity.prefix`. The other two returned `native_library_unsupported` at `System.loadLibrary`. The variants used the same package, version, launcher, ABI and DEX version as the strings sample.

## Separate ARM64 engine check

The [development worker](../engine/README.md) ran the original Airhand 1.0.3
ARM64 library from the same SHA-256 above in a restricted offline Java process.
The ELF and all four dependencies loaded in the guest. The API 23 resolver
needed two additional network-interface symbols, with enumeration denied.
The probe reached the original `Native.init(String)` export, observed one
guest log write during that call and returned with no pending JNI exception.
A separate `protocolVersion()` call returned 10, matching the original code.
A missing export failed. This test calls the exports directly. It does not
execute the APK's Application or change the Rust launch result above.

## Repeated input

The Release helper handled 10,000 sequential click requests for each sample. Each request used the latest target ID and checked the returned label. The previous implementation exhausted the launch budget on Compose click 196. A regression test now performs 300 state changes. The 10,000-click runs exercised the JSON session. The separate offscreen macOS checks used AppKit mouse events on the Java button and both Kotlin buttons. They verified the rendered result, including leaving and re-entering the conditional details branch.

## macOS file-open checks

A local Swift harness delivered the two signed sample APKs to `DroidNestAppDelegate` via the URL and filename callbacks before the handler was installed. Both requests reached separate sessions through the packaged helper. Reopening identical content preserved a session clipboard value. A missing input left the active session alone. A test copy with a valid sample manifest and no DEX failed its automatic update. The catalog, original session clipboard and both running sessions survived. Importing the other build of the same package retired the replaced session and copy. A fresh model loaded the two records from a temporary catalog and reopened the previously installed Compose build.

These sample checks called the delegate directly. A separate desktop run used Finder with the original Airhand APK. With DroidNest registered for APKs and the app quit, double-clicking installed a copy with the same SHA-256 and opened the login screen. Switching to English recreated the Activity. Another double-click kept that window and its language. Quitting and double-clicking reused the installed artifact ID and opened a fresh Chinese login screen. Command-W closed the Activity and released its worker. The pre-existing unrelated catalog entry remained intact.

## Reproduce

Build the tracked samples with an Android SDK (platform 35), Gradle 8.11.1 and JDK 21. The JNI samples also need Android NDK 27.2.12479018 to compile their C sources on macOS or Linux. APKs, signing material and machine-specific paths stay outside version control. The verifier records the supplied APK path in its JSON.

```bash
gradle --no-daemon -p samples/compose assembleDebug
gradle --no-daemon -p samples/views assembleDebug
gradle --no-daemon -p samples/jni assembleDebug
gradle --no-daemon -p samples/strings assembleDebug
export DROIDNEST_STRINGS_APK="$PWD/samples/strings/build/outputs/apk/debug/strings-debug.apk"
export DROIDNEST_JNI_APK="$PWD/samples/jni/build/outputs/apk/debug/jni-debug.apk"
export DROIDNEST_COMPOSE_APK="$PWD/samples/compose/build/outputs/apk/debug/sample-debug.apk"
export DROIDNEST_VIEWS_APK="$PWD/samples/views/build/outputs/apk/debug/views-debug.apk"
export DROIDNEST_AIRHAND_APK=/absolute/path/to/Airhand-1.0.3-release.apk
export JAVA_HOME="$(/usr/libexec/java_home -v 21)"
gradle --no-daemon -p engine assembleEngine
export DROIDNEST_ENGINE_TEST_CLASSES="$PWD/engine/build/engine"
cargo test --locked --manifest-path runtime/Cargo.toml -- --include-ignored
cargo build --release --locked --manifest-path runtime/Cargo.toml
DROIDNEST_RUNTIME_PATH="$PWD/runtime/target/release/droidnest-runtime" swift test --package-path macOS --filter 'InteractiveApkTests|JniCounterTests'
python3 -B scripts/test_verify_real_apk.py
./scripts/verify-real-apk.sh "$DROIDNEST_COMPOSE_APK"
./scripts/verify-real-apk.sh "$DROIDNEST_VIEWS_APK"
./scripts/verify-real-apk.sh "$DROIDNEST_JNI_APK"
./scripts/verify-real-apk.sh "$DROIDNEST_STRINGS_APK"
# Use the local engine for the positive acceptance path.
export DROIDNEST_ENGINE_RUNTIME="$HOME/Applications/DroidNest.app/Contents/Helpers/droidnest-runtime"
DROIDNEST_RUNTIME_PATH="$DROIDNEST_ENGINE_RUNTIME" ./scripts/verify-real-apk.sh "$DROIDNEST_AIRHAND_APK"
python3 -B scripts/test_airhand_engine.py
```

Run `cargo test --locked --manifest-path runtime/Cargo.toml` for self-contained tests. The ignored tests require local APKs and the key service test classes. Build all four current samples before running the interactive tests in `runtime/tests/input.rs`. The opt-in Swift tests import the APKs with a temporary catalog and dispatches clicks through the same AppModel used by SwiftUI. Set `DROIDNEST_RUNTIME_PATH` and the corresponding sample APK paths to enable them. The shell verifier checks startup and shutdown without sending clicks. The verifier builds a temporary release helper unless `DROIDNEST_RUNTIME_PATH` points to an executable. The verifier now requires `viewKind: rendered` in addition to a complete lifecycle. A diagnostic, blank text or a layout without visible controls exits 1. Compare actual controls and interaction separately. A standalone Spacer yields `layoutOnly`. A startup failure has `startupFailure`, `viewKind: missing` and `lifecycleComplete: false`.

## Limits

For the Rust loader, the launcher and custom Application must live in the same DEX. There is no ART, general cross-DEX linking, split APK loading, Android system image, general JNI environment or full Compose state engine. Preferences last for one launch. The lightweight interpreter only transports raw keys and pointer events. The experimental worker supports taps and a limited keyboard. Audio, camera, background services and authenticated sessions have not been verified.

## Isolated JVM startup

The hash-pinned original Airhand release also ran through the separate
[Android startup test](../engine/README.md#application-startup-check).
Conversion accounted for 4,287 classes and 18,225 declared methods.
With Android API 35 framework resources, two providers initialized, the
original Application returned from onCreate, one native call returned and
one guest log write was observed. The app resource label was 来控鸭·测试服 and
the phone launcher was app.airhand.android.ui.MainActivity. An additional
class-loading probe verified 4,283 classes. Four referenced the unavailable
legacy android.view.RenderNode API. Those paths remain unverified. The
default Rust session still reports its original native library error.

The independent frame test rendered the original Compose login page at
400 × 760. Tapping the empty form produced a red validation state. The
phone field displayed the three typed digits. The language popup showed
简体中文 and English and closed on Back. No SMS, login, live connection or
remote control was exercised.

## Online acceptance remains open

On December 28, 2026, the pinned Airhand 1.0.3 APK rendered its login page
with the local worker. The verifier reported a complete lifecycle, no first
unsupported operation and clean shutdown. The following checks were separate.

| Check | Evidence |
| --- | --- |
| Login service | A sandboxed HTTPS GET to the APK's configured installation challenge endpoint returned HTTP 200 with the expected challenge format. No phone number or code was sent. |
| Original login form | The offline test entered synthetic digits and captured one signed submission. SunEC verified the signature against the submitted public key and rejected a modified challenge. The fixture returned HTTP 401. |
| Session keys | AES rejected mismatched authenticated data. The EC private key stayed in the broker. Reopening the store within the same session returned the public certificate. A deleted handle failed and a replacement key signed successfully. |
| Native controller | The original library generated and reused an identity. Two loopback runs in the offline sandbox produced distinct handles, connecting and disconnected events, empty session polls and normal stops. Calls on retired handles returned `notConnected`. |
| Host | A slow refresh did not displace 32 queued keys. Session isolation and failure propagation passed. |
| Restricted relay | The original controller used the APK endpoint and certificate pin. The live probe sent 5 datagrams and received 6, then reported an authentication rejection. A second run sent 4 and received 5 with the same result. The probe supplied no account token. |
| Login challenge | A separate HTTPS probe fetched the public challenge. The offline APK signed that challenge and an independent verifier accepted the signature and rejected a modified message. The login POST stayed in the local fixture. |
| Navigation | Explicit same-package launches preserved Intent extras, recreation and Back. The worker resolved the declared SessionActivity. No authenticated session was launched. |
| Video | A local H.264 fixture ran through MediaCodec callbacks, Surface, TextureView and the software canvas. The check discarded one frame and verified pixel colors and the presentation timestamp of the next. |
| Cancellation | Closing the input pipe during conversion stopped the network startup and removed its temporary directory. A separate packaged session created and released its private relay socket. |

No SMS was requested. Account login, authenticated relay registration, device
consent, actual remote video, input and reconnect remain unverified. The
current relay scope excludes alternative hosts and direct connections. Test
with a dedicated account and a consenting endpoint. Keys are session-only.

### Local build and test scope

The complete local engine was retested using the installed helper. A cold
session produced frame 1 in 9.42 seconds on one Apple Silicon Mac. After
30 alternating popup and Back requests the resident size of the worker
was about 558 MiB. The point sample after three seconds of idle time was
0.0% CPU. These are single-run observations. An injected JVM process exit
returned `engine_shutdown_failed` and no successful lifecycle completion.
The helper removed its work directory.

Finder tests covered the local builds before the final session-key and
network-control changes. On the final build Launch Services still selected
DroidNest, the Swift file-open test and the installed helper completed, and
the four sample APKs rendered. The Mac locked during the final desktop
recheck. The web confirmation dialog, Dock pinning, live relay and media
paths have not been accepted. Changing language survives an Activity
recreation inside a session. It currently resets on a fresh launch.
