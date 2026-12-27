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
