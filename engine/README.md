# macOS engine validation

This is a development worker for a single hash-pinned APK. The Swift app and
the default Rust interpreter do not select this worker. Do not point its class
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
worker currently handles the two static signatures exercised by the probe.

## Component inventory

The Gradle lock records resolved dependencies. Review the full closure, native
objects, framework resources and Java runtime before distributing any engine.

- [unidbg](https://github.com/zhkl0228/unidbg) 0.9.9 uses Apache-2.0 and supplies
  Android user-space libraries. Those libraries need their own notice review.
- [Unicorn](https://github.com/unicorn-engine/unicorn) includes GPL-2.0 code.
  The software CPU backend and its transitive components stay local to this
  experiment pending distribution review.
- The development JDK comes from the machine. No JRE or Android image is shipped.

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
