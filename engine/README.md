# macOS engine validation

This is a development worker for a single hash-pinned APK. The app packaged with
`--local-engine` selects it only after verifying the exact APK digest. Do not point its class
path at an untrusted directory. Do not run guest tests via a bare JVM or Gradle.

Use JDK 21 and Gradle 8.11.1 on Apple Silicon. Build dependencies on the host
before starting the offline worker.

```sh
python3 -B engine/test_runner.py
gradle --no-daemon -p engine assembleEngine
python3 -B engine/run.py engine/build/engine native "$DROIDNEST_AIRHAND_APK"
```

The launcher only passes a private copy of the verified input. It enforces a
deadline and cleans up the worker directory. The development sandbox restricts
file contents, network and child processes. The installed Java runtime, system
libraries and staged engine are trusted. A JVM class loader alone provides no
OS isolation. This setup is not approved for arbitrary APKs or redistribution.

The native probe resolves the original ELF in the ARM64 guest, checks JNI entry,
pending exceptions and return PC, counts log writes without exporting log text,
and compares a separate exported integer result with the APK's implementation.
The offline interface enumeration service reports permission denied. The
worker supports nine static JNI signatures including nullable strings, controller
handles, session byte arrays and acknowledgements. Its guest event loop supports
nonblocking event counters, epoll watches on those counters and timed futex
waits. Internet datagrams return EPERM in offline and web modes. The restricted
relay option activates the [single-peer broker](../docs/runtime-protocol.md#permission-and-state-boundaries).
The APK retains its own QUIC and certificate verification.

## Component inventory

The Gradle lock records resolved dependencies. Review the full closure, native
objects, framework resources and Java runtime before distributing any engine.

- [unidbg](https://github.com/zhkl0228/unidbg) 0.9.9 uses Apache-2.0 and supplies
  Android user-space libraries. Those libraries need their own notice review.
- [Unicorn](https://github.com/unicorn-engine/unicorn) includes GPL-2.0 code.
  The software CPU backend and its transitive components stay local to this
  experiment pending distribution review.
- JCodec 0.2.5 decodes AVC in software. The local package includes its [license](third-party/jcodec-LICENSE).
- The local build uses jlink to include JDK 21 modules. The JRE license files remain in the local bundle. No Android system image is used.

## Application startup check

```sh
python3 -B engine/run.py engine/build/engine android "$DROIDNEST_AIRHAND_APK"
```

This runs two restricted JVMs in sequence. The first converts the original DEX
to a temporary JAR with [dex2jar](https://github.com/ThexXTURBOXx/dex2jar)
2.4.39. It preserves DEX class and method names, models constructor calls made
directly to an ancestor, refines merged references at use sites, and links
static native calls to the ARM64 guest. Conversion exceptions or a missing
method stop the run. The original APK remains the framework resource path.

The second JVM keeps verification enabled and starts the app in
[Robolectric](https://robolectric.org/architecture/) 4.16.1 with its Android 15
framework JAR, native graphics and paused main looper. The monitor installs
same-process providers before Application.onCreate. The test checks both
providers, the actual Application, JNI and log counts, localized resource and
the launcher Activity. This checks startup only. It does not sign, patch or
rebuild the input APK. JNI signatures other than the two above are rejected
at the point of invocation. This experiment is not a general ART replacement.

Run `python3 -B engine/run.py engine/build/engine frames "$DROIDNEST_AIRHAND_APK"`
to exercise the original login screen. At 400 × 760 and 160 dpi the test
checks rendered pixels for the login button and validation border, types
three test digits in the phone field, opens the language popup and closes
it with Back. It does not request an SMS or submit credentials.

## Local desktop build

Run `./build.sh` from the repository root on Apple Silicon with JDK 21
and jlink. It finds Gradle 8.11.1 in the wrapper cache or uses Gradle on
PATH. Set `GRADLE` to override discovery. The output is `DroidNest.dmg` in
the repository root. The script does not install the app.

After manually copying the app to `~/Applications`, verify the installed helper.

```sh
export DROIDNEST_ENGINE_RUNTIME="$HOME/Applications/DroidNest.app/Contents/Helpers/droidnest-runtime"
python3 -B scripts/test_airhand_engine.py
DROIDNEST_RUNTIME_PATH="$DROIDNEST_ENGINE_RUNTIME" ./scripts/verify-real-apk.sh "$DROIDNEST_AIRHAND_APK"
```

The separate probe `python3 -B engine/run.py engine/build/engine controller "$DROIDNEST_AIRHAND_APK"`
checks the APK's identity round trip, starts its native controller twice against
a loopback address with networking denied, observes connecting and disconnected
events and checks that stopped handles no longer accept commands.

The key service tests use synthetic data. The login test drives both fields of
the original form offline. A test-only HTTPS handler supplies a challenge and
returns HTTP 401. An independent JCA provider checks the installation signature
and rejects a changed challenge. No credentials or SMS requests leave the test.
The test classes are excluded from the packaged engine.

```sh
export JAVA_HOME="$(/usr/libexec/java_home -v 21)"
export DROIDNEST_ENGINE_TEST_CLASSES="$PWD/engine/build/engine"
cargo test --locked --manifest-path runtime/Cargo.toml --bin droidnest-runtime java_ -- --ignored
python3 -B engine/run.py engine/build/engine net offline
# Optional network policy probe. This sends an HTTPS HEAD to Maven Central.
python3 -B engine/run.py engine/build/engine net web
```

The desktop starts offline. Switching to web or restricted relay mode clears
session data. Use dedicated test accounts. The development sandbox and local
ad-hoc signature are for validation on the build machine.

## Transport and rendering checks

Run these after assembling the engine and exporting the variables above.
The first two checks use local loopback and generated video, respectively.

```sh
cargo test --locked --manifest-path runtime/Cargo.toml --bin droidnest-runtime java_relay_controller -- --ignored --nocapture
python3 -B engine/run.py engine/build/engine video "$DROIDNEST_AIRHAND_APK"
```

The next checks contact the pinned build's services only when explicitly
enabled. The first requires the original controller to exchange packets
and receive an authentication rejection without supplying credentials.
The second makes a public GET in a separate test process and verifies the
original form's signature offline. The login POST never leaves the fixture.

```sh
DROIDNEST_LIVE_RELAY=1 cargo test --locked --manifest-path runtime/Cargo.toml --bin droidnest-runtime java_relay_controller -- --ignored --nocapture
DROIDNEST_LIVE_CHALLENGE=1 cargo test --locked --manifest-path runtime/Cargo.toml --bin droidnest-runtime java_login_request -- --ignored --nocapture
```

The software surface accepts progressive 8-bit H.264 4:2:0 in Annex B format,
with dimensions bounded by the configured macroblock grid. Timed releases
display the latest decoded frame on the next canvas pass. There is no
audio synchronization or hardware decoding. The relay UI requests a refresh
every 100 ms, with busy ticks coalesced. This interval does not guarantee a
specific frame rate. See the [compatibility matrix](../docs/compatibility-matrix.md)
for the remaining authenticated checks.
