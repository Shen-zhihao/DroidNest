# Host-to-runtime protocol

The macOS host communicates with the Rust runtime through the `droidnest-runtime` executable. Inspection and the initial process session never execute APK code.

## Command

```text
droidnest-runtime inspect <apk-path>
droidnest-runtime session <apk-path> [--storage-root <path>] [--native-report] [--web-session | --relay-session]
```

- `inspect` writes exactly one JSON object to stdout.
- `--help` and `--version` print plain text and exit with code `0`.
- The host ignores stderr and maps the stable `error.code` value to a localized message.

## Response envelope

Success (exit code `0`):

```json
{
  "ok": true,
  "data": {
    "packageName": "com.example.notes",
    "versionCode": 42,
    "versionName": "1.2.3",
    "abis": ["arm64-v8a", "x86_64"],
    "permissions": [
      "android.permission.INTERNET",
      "android.permission.CAMERA"
    ]
  }
}
```

Failure (exit code `1` for inspection errors, `2` for invalid arguments):

```json
{
  "ok": false,
  "error": {
    "code": "manifest_invalid",
    "message": "AndroidManifest.xml is invalid: ..."
  }
}
```

`data` appears only when `ok` is `true`; `error` appears only when `ok` is `false`. Optional manifest fields are always present in `data` and are `null` when absent.

## Runtime session

```text
droidnest-runtime session <apk-path> [--storage-root <path>] [--native-report] [--web-session | --relay-session]
```

The session inspects the APK, selects the DEX containing the MAIN/LAUNCHER Activity and emits `ready`. Neither `inspect` nor `ready` executes Application code. The first `start_activity` initializes the Application, runs the supported Activity entry path and follows up to four redirects, including redirects to the same class. A successful launch emits `created`, one `view`, `started` and `resumed`. The Activity can still have a diagnostic View.

Ready event:

```json
{
  "event": "ready",
  "data": {
    "package": {
      "packageName": "com.example.notes",
      "versionCode": 42,
      "versionName": "1.2.3",
      "abis": ["arm64-v8a"],
      "permissions": []
    },
    "activity": {
      "className": "com.example.notes.MainActivity",
      "dexVersion": "035",
      "declaredMethodCount": 3,
      "onCreateCodeUnits": 12
    },
    "applicationClass": "com.example.notes.NotesApp",
    "launchActivity": "com.example.notes.MainActivity"
  }
}
```

### Application startup

`ready.data.applicationClass` is the resolved manifest Application name, defaulting to `android.app.Application`. A custom class must extend Application and exist in the launcher DEX. The runtime initializes its class hierarchy, runs the no-argument constructor, attaches a base context and calls `onCreate()`. Activity redirects share the same Application, static fields and preference files. Each Activity gets its own base context.

The compatibility profile returns `24` for `Build.VERSION.SDK_INT`. The supported `MODE_PRIVATE` SharedPreferences calls cover string, integer and boolean reads, defaults, `contains`, buffered edits, removal, clearing and `apply`. The data lives in memory for this launch. Durable `commit` and filesystem-backed preferences are unsupported. A limited single-thread executor can queue Runnable callbacks during initialization. They run cooperatively after `onCreate` returns, before the first Activity. This does not create Android threads.

On startup failure the session emits an `error` with `error.startup`. There is no Activity or View event. Repeating `start_activity` returns the cached failure and `shutdown` emits `stopped`. Starting again after success returns `activity_already_started` while the Activity is resumed.

```json
{"event":"error","error":{"code":"application_startup_failed","message":"com.example.notes.NotesApp failed during onCreate at Ljava/lang/System;->loadLibrary (native_library_unsupported)","startup":{"className":"com.example.notes.NotesApp","phase":"onCreate","cause":"native_library_unsupported","operation":"Ljava/lang/System;->loadLibrary","library":"notes","method":"Lcom/example/notes/Native;-><clinit>","programCounter":9,"opcode":113,"depth":1}}}
```

- Top-level startup codes are `application_class_missing`, `execution_limit` and `application_startup_failed`. The nested `cause` preserves the specific failure. The Swift host maps a native library failure to a localized message.
- `phase` identifies `resolve`, `classInitializer`, `<init>`, `attachBaseContext`, `onCreate` or `queuedTask`. `operation` identifies the blocked operation. `method` names the executing method when available. `programCounter` is a DEX code-unit offset, `opcode` is a number and `depth` includes suspended initializers. These location fields may be null when no instruction ran.
- `library` is optional and restricted to short library identifiers supplied to `System.loadLibrary`. Paths passed to `System.load` are omitted. Neither call loads native code.

### Bounded JNI integer calls

A normal session can interpret a small subset of `arm64-v8a` JNI leaf functions in Rust. The runtime reads the selected bytes directly from the same APK archive as the DEX. It never calls a host linker, grants executable permissions or jumps to a guest address. No Android image or host-side NDK installation is needed to run the built fixture.

- The declaring class must request its own library from `<clinit>`. A session supports one standalone library, up to 1 MiB compressed and decompressed, with 1–32 static native methods. Signatures accept up to six `int` or `java.lang.String` arguments and return one of those types. A DEX containing the `CriticalNative` marker is conservatively excluded because it can use a different calling convention.
- Binding checks the little-endian ARM64 ELF, disjoint 4 KiB page mappings, dynamic symbol and string tables, GNU or SysV symbol lookup and the JNI names. All declarations must bind to distinct exports. Libraries using platform dependencies, relocations, initialization hooks, versions, dynamic registration or additional exports fall outside this subset.
- Each integer-only function consists of up to 16 instructions including a final `RET`. The interpreter accepts a subset of 32-bit moves, adds, subtracts and multiply-adds. Parameters begin in `w2`, the result is read from `w0` and arithmetic wraps at 32 bits. Integer-only functions have no JNI environment access, stack operations or branches. A full validation pass precedes binding. The runtime charges the interpreted instructions to the calling event.
- When the first active use happens on a click, the session retains the archive until the binding can be made. The session keeps validated instruction data for subsequent clicks. Unsupported libraries remain `native_library_unsupported`. An unbound native method fails with `unsupported_method`.
- A successful `view` or click `ack` can include `interpretedJniCalls`, the number of completed JNI calls in that event. The field is absent for zero calls. `--native-report` controls failure diagnostics only.

```json
{"event":"view","interpretedJniCalls":1,"view":{"type":"text","text":"13"}}
```

### Managed JNI strings

A separate ARM64 subset handles static JNI methods with a string parameter or return type. The interpreter validates a straight-line sequence of up to 64 instructions. It supports register moves, a bounded save area for preserved registers, loads from the virtual JNI table, calls through known table entries and read-only string literals addressed by `ADR` or `ADRP` plus `ADD`. The guest has no general memory, branch, syscall or host pointer access.

| Interfaces | Behavior |
| --- | --- |
| `NewLocalRef`, `DeleteLocalRef` | Aliases preserve object identity. Deleting one handle leaves other handles live. A null local reference round-trips as null. |
| `GetStringLength`, `GetStringChars`, `NewString`, `ReleaseStringChars` | Lengths count UTF-16 code units. A requested prefix must fit the borrowed buffer and end on a complete Unicode scalar. |
| `GetStringUTFLength`, `GetStringUTFChars`, `NewStringUTF`, `ReleaseStringUTFChars` | Lengths count modified UTF-8 bytes without the final terminator. NUL uses two bytes and supplementary characters use two three-byte surrogate encodings. |

One invocation owns its local references and character buffers. Returned strings keep their Java identity after that frame ends. The frame admits up to 32 local handles, 16 character borrows, a 128-byte register save area and a 64 KiB accounting budget for string data. Borrowed buffers are opaque and must be released with the matching object and API. A literal is limited to 4 KiB. The interpreter charges the guest instruction count plus a unit per 32 bytes of tracked string work.

An unsupported instruction, call-table entry or broken reference lifetime prevents binding. Runtime argument and range failures return `invalid_jni_call` and include `error.operation` for the offending DEX method, without any string contents. An Application failure retains the original `error.startup` envelope. The verifier copies the operation to `firstUnsupportedOperation`. The bridge does not implement JNI exceptions, global references, arbitrary object methods, mutation of borrowed buffers or external Android libraries.

### Optional native library report

The verifier passes `--native-report`. Normal macOS sessions leave it off. After a named `System.loadLibrary` request blocks Application or Activity startup, the runtime can add `error.nativeReport` to the original rejection. An Activity-level rejection keeps its `native_library_unsupported` code and omits `error.startup`. No guest code is loaded. `inspect` and `ready` remain unchanged.

```json
{
  "library": "notes",
  "classDescriptor": "Lcom/example/notes/Native;",
  "declaredNativeMethods": 1,
  "status": "present",
  "variants": [
    {
      "abi": "x86_64",
      "status": "inspected",
      "dependencies": ["libc.so"],
      "jniOnLoad": false,
      "jniExports": 1,
      "matches": [
        {"method":"init","descriptor":"(Ljava/lang/String;)V","symbol":"Java_com_example_notes_Native_init"}
      ]
    }
  ]
}
```

The report looks for direct `lib/<abi>/lib<library>.so` members. The top-level status is `present`, `not_packaged` or `limit_exceeded`. The ABI status can be `inspected`, `invalid_elf`, `abi_mismatch`, `unsupported_abi`, `metadata_unavailable`, `unreadable` or `limit_exceeded`. A missing packaged library may be supplied by Android at runtime.

An inspected variant reports direct `DT_NEEDED` entries, whether it exports `JNI_OnLoad` and the count of visible `Java_` functions. The runtime compares short and signature-qualified JNI names with native declarations in the class that issued the load request. Name matches are candidates only. They do not prove calling convention compatibility, dynamic registration or successful execution.

The probe reads the same open ZIP used for the launcher DEX. It examines up to eight variants with separate limits on compressed input and decompressed output, each 32 MiB per library and 64 MiB in total. It requires little-endian ELF metadata and readable dynamic sections. Limits on tables, strings and matches keep the report bounded. A rejected launch remains rejected regardless of the diagnostic result.

### Activity events


```json
{"event":"activity","activity":{"className":"com.example.notes.MainActivity","state":"resumed"}}
```

`ready.data.launchActivity` records the manifest launcher Activity. Each
`activity` event records the currently active Activity, so a bounded launcher
redirect can change the lifecycle class without changing the launch identity.

Basic View event:

```json
{"event":"view","view":{"type":"text","text":"Hello from DroidNest"}}
```

Diagnostic View events use the distinct `diagnostic` type. When the runtime
knows the first blocked call, the node also includes
`firstUnsupportedOperation`.

```json
{"event":"view","view":{"type":"diagnostic","title":"Compose Runtime","detail":"Compose Runtime 桥接停在 Ly0/f0;->setContent","firstUnsupportedOperation":"Ly0/f0;->setContent"}}
```

The supported lifecycle commands are `{"command":"start_activity"}`, `{"command":"stop_activity"}`, and `{"command":"shutdown"}`. `stop_activity` emits `paused`, `stopped`, and `destroyed`. `shutdown` performs the same cleanup when the Activity is running, then emits the `stopped` event and exits with code `0`.

Input commands carry a request ID and are acknowledged by the same session.

```json
{"command":"input","requestId":"input-1","input":{"kind":"pointerDown","x":10,"y":20,"key":null,"modifiers":[]}}
```

```json
{"event":"ack","requestId":"input-1","ack":{"kind":"pointerDown","handled":false}}
```

A button with a `targetId` is actionable. The ID is an opaque unsigned integer scoped to this running Activity. Send the ID from the latest snapshot back to the same session. Buttons with no ID are disabled in SwiftUI.

```json
{"command":"input","requestId":"tap-1","input":{"kind":"click","targetId":6,"modifiers":[]}}
```

A successfully executed guest callback returns one correlated `ack` with the updated full View at the top level. The host validates the request ID and input kind before publishing the update. No extra View or lifecycle event follows.

```json
{"event":"ack","requestId":"tap-1","ack":{"kind":"click","handled":true},"view":{"type":"column","children":[{"type":"text","text":"Ready"},{"type":"button","text":"Back","targetId":6}],"spacing":12,"padding":20}}
```

A missing, detached or unknown target, a disabled button, a removed listener and a stopped Activity return `handled:false` without a View. The runtime resolves Android `View.OnClickListener.onClick(View)` on the registered DEX instance. Captured fields and previously attached widgets retain their identity. If a callback fails, a correlated `error` replaces the acknowledgement. The session discards the failed guest execution so partial mutations cannot surface on later inputs. The Swift host closes only that session and prompts the user to restart it. Input response lines are limited to 1 MiB including the newline. Oversized snapshots produce a correlated `response_too_large` error.

Material 3 buttons can also expose a `targetId` when enabled and bound to an executable Kotlin `Function0.invoke()`. The bridge supports scalar `mutableStateOf` values created in the Activity or inside a compiled `remember` initializer. If a click changes one of these values, the runtime evaluates the installed content again in the same Activity. It publishes a new tree with fresh target IDs. A click on a previous generation returns `handled:false`. The runtime retains slots across evaluations of one installed content callback. Named Composer calls use the content and group path, DEX call site and sibling occurrence. `changed` compares the supported key values before the compiler selects a cached value or reruns its initializer. A pass drops slots for branches it no longer visits. Replacing content or entering another Activity starts fresh. The subset allows up to 64 nested scopes and 4,096 slots per pass. It does not implement general movable groups, arbitrary Kotlin equality, effects, `rememberSaveable` or a Compose snapshot engine.

Keyboard events use the same input command and are scoped to the session that
received the request. `key` contains the printable key or the platform key
name supplied by the host. `modifiers` contains zero or more of `shift`,
`control`, `option`, `command`, `capsLock`, and `function`.

```json
{"command":"input","requestId":"key-1","input":{"kind":"keyDown","x":null,"y":null,"key":"a","modifiers":["command"]}}
```

```json
{"event":"ack","requestId":"key-1","ack":{"kind":"keyDown","handled":false}}
```

The host emits a matching `keyUp` event when the native key-up event arrives.
The runtime acknowledges both events in the owning session. `handled:false`
means the current runtime has accepted the transport message but has not yet
dispatched it into Android View or Activity behavior.

Clipboard commands keep their state inside one runtime session. A new session
starts with an empty clipboard, and stopping the session discards its value.

```json
{"command":"clipboard","requestId":"clipboard-write-1","clipboard":{"operation":"write","text":"hello"}}
```

```json
{"event":"clipboard","requestId":"clipboard-write-1","clipboard":{"operation":"write","text":"hello"}}
```

```json
{"command":"clipboard","requestId":"clipboard-read-1","clipboard":{"operation":"read","text":null}}
```

```json
{"event":"clipboard","requestId":"clipboard-read-1","clipboard":{"operation":"read","text":"hello"}}
```

Clipboard `write` requires a string `text`. `read` ignores the request text.
Invalid clipboard payloads return `invalid_clipboard_request`, and an
operation other than `read` or `write` returns
`invalid_clipboard_operation`.

Application storage commands are scoped to the storage root supplied when the
session starts. The host assigns one root to each installed artifact ID. Storage
paths are relative files, and the runtime rejects absolute paths, parent
components, and symlinks that leave the root.

```text
droidnest-runtime session <apk-path> --storage-root <application-data-path>
```

```json
{"command":"storage","requestId":"storage-write-1","storage":{"operation":"write","path":"preferences/state.txt","text":"hello"}}
```

```json
{"event":"storage","requestId":"storage-write-1","storage":{"operation":"write","path":"preferences/state.txt","text":null}}
```

```json
{"command":"storage","requestId":"storage-read-1","storage":{"operation":"read","path":"preferences/state.txt","text":null}}
```

```json
{"event":"storage","requestId":"storage-read-1","storage":{"operation":"read","path":"preferences/state.txt","text":"hello"}}
```

`delete` removes one file and succeeds when the file is already absent.
Invalid payloads return `invalid_storage_request`, a path that leaves the
application root returns `storage_path_traversal`, and an unavailable or
failed root returns `storage_unavailable` or `storage_io_error`.

Stopped event:

```json
{"event":"stopped"}
```

The session loads DEX metadata and code items into Rust data structures, interprets a small `onCreate` instruction subset, builds a serializable View tree, and simulates the Activity lifecycle. The supported subset includes register moves such as `move-object/from16`, constants, `const-class`, object allocation placeholders, casts, static field values, filled arrays, range and non-range invokes, and simple branches. The View bridge creates Text, Button, Image, Column, Row, Scroll, and Spacer nodes. `ViewGroup.addView` appends children to Column and Row nodes, and `Activity.setContentView` assigns the root. Invalid or unsupported instructions produce an `error` event and leave the session running.

Session-only error codes are `unsupported_command` for an unknown JSON command, `invalid_request` for malformed JSON, `input_error` when stdin cannot be read, `launch_activity_missing` when the manifest has no Activity, `dex_missing` when `classes.dex` is absent, `dex_too_large` when the DEX search exceeds 256 MiB, `dex_unreadable` when the entry cannot be read, `dex_invalid` when the DEX structure is invalid, `activity_class_missing` when the manifest class is absent from the searched DEX files, `unsupported_opcode` for an instruction outside the subset, `unsupported_method` for an unknown bridge target, `view_missing` when `onCreate` produces no root View, `invalid_clipboard_request` and `invalid_clipboard_operation` for malformed clipboard commands, `invalid_storage_request` for malformed storage commands, `storage_unavailable` when no storage root was supplied, `storage_path_traversal` for a path outside the root, and `storage_io_error` for a filesystem failure. These events do not use the `ok` response envelope.

## Data fields

| Field | Type | Meaning |
| --- | --- | --- |
| `packageName` | string | Required `package` attribute of the `<manifest>` element. |
| `versionCode` | integer or `null` | `android:versionCode` integer from `<manifest>`. |
| `versionName` | string or `null` | Literal `android:versionName` string from `<manifest>`; unresolved resource references are `null`. |
| `abis` | string array | Deduplicated ABIs that contain a direct `lib/<abi>/*.so` entry. Known ABIs are ordered `arm64-v8a`, `armeabi-v7a`, `armeabi`, `x86_64`, `x86`, `riscv64`, followed by any other names in lexical order. |
| `permissions` | string array | Deduplicated `android:name` values from `<uses-permission>`, `<uses-permission-sdk-23>`, and `<uses-permission-sdk-m>`, in manifest order. Missing or empty names are skipped. |

## Error codes

| Code | Exit code | Meaning |
| --- | --- | --- |
| `unsupported_package_kind` | `1` | The path does not have an `.apk` extension. Bundle formats are not inspectable yet. |
| `package_not_found` | `1` | The file does not exist. |
| `not_regular_file` | `1` | The path is a directory or another non-regular file. |
| `not_zip_archive` | `1` | The file is not a readable ZIP archive. |
| `manifest_missing` | `1` | The archive has no `AndroidManifest.xml` entry. |
| `manifest_too_large` | `1` | The uncompressed manifest exceeds 8 MiB. |
| `manifest_unreadable` | `1` | The manifest entry could not be decompressed or read. |
| `manifest_invalid` | `1` | The manifest is not valid Android binary XML, or `<manifest>` is absent. |
| `package_name_missing` | `1` | The manifest has no non-empty `package` attribute. |
| `io_error` | `1` | The package file could not be opened or read. |
| `invalid_arguments` | `2` | The command line is malformed. |
| `internal_error` | `2` | The response envelope could not be encoded. |

## Parsing limits

- The APK is opened read-only as a ZIP archive. Inspection reads ZIP entry names and `AndroidManifest.xml`. The session searches consecutive `classes.dex`, `classes2.dex`, … entries until it finds the launcher, subject to a combined 256 MiB decompressed DEX limit. All method, field and type indices stay local to that file.
- `AndroidManifest.xml` is parsed as Android binary XML: chunks, string pool (UTF-8 or UTF-16), resource map, start elements, and typed attributes. Attribute names can be resolved through the resource map when the string is empty.
- The session reads resource strings and a small compiled layout subset. Native libraries and arbitrary APK files are never extracted or loaded as native code.
- Startup, queued tasks, nested calls and redirects share a 100,000-instruction launch budget. Each click gets a new 100,000-instruction budget shared by the listener and any content refresh. Between events the runtime reuses unreachable temporary object slots. Launch objects and published widget handles stay pinned. Ordinary calls are limited to eight levels below an entry. Implicit class initialization shares a twelve-frame total limit with suspended calls. A depth or step limit emits an `execution_limit` error event. Other nested failures end the pass and preserve the failing operation, program counter and opcode in the compatibility diagnostic. Invalid numeric operands and integer division by zero use `invalid_operand` and `division_by_zero` at the entry point.
- The Compose adapter follows executed content callbacks, matched measure policies and node boundaries. It can decode a narrow subset of initial Column, Row, Spacer, Text and single-text Button content into the existing View JSON. A detached ComposeView cannot become the Activity root. Unsupported or unbalanced content yields a diagnostic. Keyboard and pointer coordinates remain transport-only.
- Cross-DEX linking, general class initialization outside the supported startup path, generalized snapshots and recomposition are deferred. Android dp values are approximated as host points.
- All chunk sizes and offsets are bounds-checked. Truncated or malformed manifests return `manifest_invalid` instead of panicking.

## Host discovery

An installed application uses only `Contents/Helpers/droidnest-runtime` in its own bundle. An absent, non-executable or external symlinked helper fails discovery. Outside a packaged application, development discovery follows this order.

1. `DROIDNEST_RUNTIME_PATH`, when set and non-empty. An unusable override is authoritative and reports the runtime as unavailable.
2. Helper locations inside a non-app development bundle, in order of Helpers, Resources, then the bundle root.
3. Development builds found by walking up to eight parent directories from the host executable and the current working directory, checking `runtime/target/release/droidnest-runtime` and `runtime/target/debug/droidnest-runtime`. When several exist, the most recently modified executable wins.

## Experimental ARM64 worker

A development build may use a separate JVM for the pinned APK. The worker
starts offline by default. It owns Android objects, the paused main
looper, Choreographer and the ARM64 guest for one session. Guest logs never
share the binary output stream. The worker emits a frame after startup and
after each accepted input. It accepts ASCII lines `tap X Y`, `key NAME`, `refresh` and
`stop` over a private pipe. The parent has at most one outstanding request.
Each reply has big endian 32-bit sequence (starts at one), cumulative JNI
calls and PNG length, then that many bytes of PNG data. The PNG limit is
655,360 bytes. The parent rejects a sequence gap, corrupt header or short
read. The frame clock advances during capture and input. Offline windows request frames on input. Web sessions request a refresh every 500 ms so posted responses can reach the UI.

The macOS development bundle can contain `Contents/Resources/AndroidEngine`
and `Contents/Resources/Java`. The helper selects the worker only for the
pinned copy, matching Application and launcher. Other inputs retain the
existing interpreter. The host receives the usual `view` or `ack.view`
with a new node type `frame`, fields `sequence`, `width`, `height` and
`png` (base64). The current viewport is 400 × 760. The first frame is 1.
An accepted `tap` with integer pixel coordinates or supported `keyDown`
returns the next frame and echoes requestId. The host scales taps relative
to the visible image. Key-up, shortcuts and unsupported keys are unhandled.
The worker has separate deadlines for translation, startup and input.
A worker failure is terminal. It cannot retry on the interpreter.

### Permission and state boundaries

The desktop starts offline. Selecting a network mode requires confirming a
restart and clears the current form. The grant ends with that session.
The command-line modes are mutually exclusive. Both require the pinned APK
and return `engine_access_denied` for other inputs. The converter stays offline.

| Option | Worker access |
| --- | --- |
| Neither | No internet sockets |
| `--web-session` | DNS and outbound TCP 443 to any domain |
| `--relay-session` | Web access plus a dedicated Unix socket for relay traffic |

In relay mode the helper matches the UDP 4433 hostname in the pinned DEX to
its HTTPS origin. It accepts one public IPv4 address, pinned for the session.
Each of up to four streams maps to a connected UDP socket. The broker sends
eight bytes containing the IPv4 address, remote port and local port in network
order. Each following frame contains a two-byte big-endian length followed by
1–65,507 bytes. Frames cannot select a destination. The JVM has no direct
UDP access. Alternate routes, arbitrary peers and direct LAN access are outside
this policy. Network startup watches stdin for closure during conversion,
key service startup and first-frame rendering. Closing the window releases
the worker and the relay broker.

The Rust helper creates a private directory and calculates the approved
digest before reporting ready. Only the verified snapshot is inspected and
converted on the engine path. A failure to prepare the copy returns
`engine_snapshot_failed`. Worker failures use `engine_startup_failed`,
`engine_input_failed` or `engine_shutdown_failed`. A failed shutdown cannot
produce a successful `destroyed` transition.

The session-scoped AndroidKeyStore subset connects to a separate local
Unix socket. The Rust process holds up to 16 keys across AES-256-GCM and
P-256 signing. The worker receives opaque handles. AES operations accept up
to 64 KiB of data and 1 KiB of authenticated context. The EC generator accepts
the signing purpose and SHA-256 digest. It exposes a self-signed certificate
for public key lookup. SHA256withECDSA signs up to 64 KiB per operation and
returns a DER signature. Deleting the entry invalidates its handle.
The broker does not persist private key material.
Closing a session discards its credentials and preferences. Hardware-backed
keys, attestation, persistent account restoration and general Android
Keystore behavior remain unsupported.
