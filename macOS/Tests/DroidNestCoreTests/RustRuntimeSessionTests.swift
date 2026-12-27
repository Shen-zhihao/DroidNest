import Foundation
import Testing

@testable import DroidNestCore

@MainActor
struct RustRuntimeSessionTests {
  @Test
  func invalidJniArgumentsHaveAFriendlyExplanation() {
    let error = RustRuntimeSessionError.rejected(code: "invalid_jni_call")
    #expect(error.localizedDescription.contains("参数"))
    #expect(!error.localizedDescription.contains("JNI"))
  }

  @Test
  func nativeLibraryFailureStopsBeforeActivityAndUsesAFriendlyMessage() throws {
    let directory = try TemporaryDirectory()
    let runtimeURL = try directory.writeExecutable(
      "runtime",
      script: """
        #!/bin/sh
        echo '{"event":"ready","data":{"package":{"packageName":"test.app","abis":[],"permissions":[]},"activity":{"className":"test.Main","dexVersion":"037","declaredMethodCount":1},"applicationClass":"test.App"}}'
        read -r command
        echo '{"event":"error","error":{"code":"application_startup_failed","startup":{"cause":"native_library_unsupported","phase":"onCreate","operation":"Ljava/lang/System;->loadLibrary"}}}'
        """
    )
    let session = RustRuntimeSession(runtimeURL: runtimeURL)
    defer { session.stop() }
    do {
      _ = try session.start(apkURL: directory.url.appendingPathComponent("sample.apk"))
      Issue.record("Expected a startup failure")
    } catch let error as RustRuntimeSessionError {
      #expect(error.localizedDescription.contains("原生库"))
      #expect(!error.localizedDescription.contains("loadLibrary"))
    }
    #expect(!session.isRunning)
    #expect(session.activityView == nil)
    #expect(session.activityState == nil)
  }

  @Test
  func decodesLayoutViewAndKeepsLegacyTextView() throws {
    let layout = try JSONDecoder().decode(
      RuntimeViewNode.self,
      from: Data(
        #"{"type":"layout","child":{"type":"text","text":"Layout"},"params":{"width":{"kind":"dp","value":16},"height":{"kind":"matchParent"},"padding":4}}"#
          .utf8
      )
    )
    #expect(
      layout
        == .layout(
          child: .text("Layout"),
          width: .dp(16),
          height: .matchParent,
          padding: 4
        )
    )

    let legacy = try JSONDecoder().decode(
      RuntimeViewNode.self,
      from: Data(#"{"type":"text","text":"Legacy"}"#.utf8)
    )
    #expect(legacy == .text("Legacy"))
  }

  @Test
  func startsSessionWithApkPathAndStopsCleanly() throws {
    let directory = try TemporaryDirectory()
    let apkURL = directory.url.appendingPathComponent("sample.apk")
    let script = """
      #!/bin/sh
      if [ "$1" != "session" ] || [ "$2" != "\(apkURL.path)" ]; then
        exit 91
      fi
      printf '%s\\n' '{"event":"ready","data":{"package":{"packageName":"com.example.demo","versionCode":42,"versionName":"1.2.3","abis":[],"permissions":[]},"activity":{"className":"com.example.MainActivity","dexVersion":"035","declaredMethodCount":2,"onCreateCodeUnits":1}}}'
      while IFS= read -r command; do
        case "$command" in
          *start_activity*)
            printf '%s\\n' '{"event":"activity","activity":{"className":"com.example.RedirectedActivity","state":"created"}}'
            printf '%s\\n' '{"event":"view","view":{"type":"text","text":"Hello from DroidNest"}}'
            printf '%s\\n' '{"event":"activity","activity":{"className":"com.example.RedirectedActivity","state":"started"}}'
            printf '%s\\n' '{"event":"activity","activity":{"className":"com.example.RedirectedActivity","state":"resumed"}}'
            ;;
          *shutdown*)
            printf '%s\\n' '{"event":"stopped"}'
            exit 0
            ;;
          *)
            exit 92
            ;;
        esac
      done
      """
    let runtimeURL = try directory.writeExecutable("droidnest-runtime", script: script)
    let session = RustRuntimeSession(runtimeURL: runtimeURL)

    let packageInfo = try session.start(apkURL: apkURL)

    #expect(packageInfo.packageInfo.packageName == "com.example.demo")
    #expect(packageInfo.activity.className == "com.example.RedirectedActivity")
    #expect(packageInfo.launchActivityClassName == "com.example.MainActivity")
    #expect(packageInfo.activeActivityClassName == "com.example.RedirectedActivity")
    #expect(packageInfo.activity.dexVersion == "035")
    #expect(packageInfo.activity.onCreateCodeUnits == 1)
    #expect(packageInfo.rootView == .text("Hello from DroidNest"))
    #expect(session.activityState == .resumed)
    #expect(session.isRunning)
    session.stop()
    #expect(session.isRunning == false)
  }

  @Test
  func mapsErrorEventToRejectedCodeAndCleansUpProcess() throws {
    let directory = try TemporaryDirectory()
    let apkURL = directory.url.appendingPathComponent("broken.apk")
    let runtimeURL = try directory.writeExecutable(
      "droidnest-runtime",
      script: """
        #!/bin/sh
        printf '%s\\n' '{"event":"error","error":{"code":"manifest_invalid","message":"detail"}}'
        exit 1
        """
    )
    let session = RustRuntimeSession(runtimeURL: runtimeURL)

    #expect(throws: RustRuntimeSessionError.rejected(code: "manifest_invalid")) {
      try session.start(apkURL: apkURL)
    }
    #expect(session.isRunning == false)
  }

  @Test
  func mapsInputErrorEventToRejectedCode() throws {
    let directory = try TemporaryDirectory()
    let apkURL = directory.url.appendingPathComponent("input-error.apk")
    let runtimeURL = try directory.writeExecutable(
      "droidnest-runtime",
      script: """
        #!/bin/sh
        printf '%s\\n' '{"event":"ready","data":{"package":{"packageName":"com.example.input","versionCode":1,"versionName":"1","abis":[],"permissions":[]},"activity":{"className":"com.example.MainActivity","dexVersion":"035","declaredMethodCount":1,"onCreateCodeUnits":1}}}'
        while IFS= read -r command; do
          case "$command" in
            *start_activity*)
              printf '%s\\n' '{"event":"activity","activity":{"className":"com.example.MainActivity","state":"created"}}'
              printf '%s\\n' '{"event":"view","view":{"type":"text","text":"Input"}}'
              printf '%s\\n' '{"event":"activity","activity":{"className":"com.example.MainActivity","state":"started"}}'
              printf '%s\\n' '{"event":"activity","activity":{"className":"com.example.MainActivity","state":"resumed"}}'
              ;;
            *input*)
              printf '%s\\n' '{"event":"error","error":{"code":"input_rejected","message":"not dispatched"}}'
              ;;
            *shutdown*)
              printf '%s\\n' '{"event":"stopped"}'
              exit 0
              ;;
          esac
        done
        """
    )
    let session = RustRuntimeSession(runtimeURL: runtimeURL)

    _ = try session.start(apkURL: apkURL)
    #expect(throws: RustRuntimeSessionError.rejected(code: "input_rejected")) {
      try session.sendInput(RuntimeInputEvent(kind: "keyDown", key: "a"))
    }
    session.stop()
  }

  @Test
  func readsAndWritesClipboardThroughTheRuntimeSession() throws {
    let directory = try TemporaryDirectory()
    let apkURL = directory.url.appendingPathComponent("clipboard.apk")
    let storageRootURL = directory.url.appendingPathComponent("app-data", isDirectory: true)
    let runtimeURL = try directory.writeExecutable(
      "droidnest-runtime",
      script: """
        #!/bin/sh
        if [ "$3" != "--storage-root" ] || [ "$4" != "\(storageRootURL.path)" ]; then
          exit 91
        fi
        printf '%s\\n' '{"event":"ready","data":{"package":{"packageName":"com.example.clipboard","versionCode":1,"versionName":"1","abis":[],"permissions":[]},"activity":{"className":"com.example.MainActivity","dexVersion":"035","declaredMethodCount":1,"onCreateCodeUnits":1}}}'
        clipboard_text=""
        storage_text=""
        while IFS= read -r command; do
          request_id=$(printf '%s' "$command" | sed -n 's/.*"requestId":"\\([^\"]*\\)".*/\\1/p')
          case "$command" in
            *start_activity*)
              printf '%s\\n' '{"event":"activity","activity":{"className":"com.example.MainActivity","state":"created"}}'
              printf '%s\\n' '{"event":"view","view":{"type":"text","text":"Clipboard"}}'
              printf '%s\\n' '{"event":"activity","activity":{"className":"com.example.MainActivity","state":"started"}}'
              printf '%s\\n' '{"event":"activity","activity":{"className":"com.example.MainActivity","state":"resumed"}}'
              ;;
            *storage*write*)
              storage_path=$(printf '%s' "$command" | sed -n 's/.*"path":"\\([^\"]*\\)".*/\\1/p')
              storage_text=$(printf '%s' "$command" | sed -n 's/.*"text":"\\([^\"]*\\)".*/\\1/p')
              printf '{"event":"storage","requestId":"%s","storage":{"operation":"write","path":"%s","text":null}}\\n' "$request_id" "$storage_path"
              ;;
            *storage*read*)
              storage_path=$(printf '%s' "$command" | sed -n 's/.*"path":"\\([^\"]*\\)".*/\\1/p')
              printf '{"event":"storage","requestId":"%s","storage":{"operation":"read","path":"%s","text":"%s"}}\\n' "$request_id" "$storage_path" "$storage_text"
              ;;
            *storage*delete*)
              storage_path=$(printf '%s' "$command" | sed -n 's/.*"path":"\\([^\"]*\\)".*/\\1/p')
              storage_text=""
              printf '{"event":"storage","requestId":"%s","storage":{"operation":"delete","path":"%s","text":null}}\\n' "$request_id" "$storage_path"
              ;;
            *\\"operation\\":\\"write\\"*)
              clipboard_text="hello from Swift"
              printf '{"event":"clipboard","requestId":"%s","clipboard":{"operation":"write","text":"%s"}}\\n' "$request_id" "$clipboard_text"
              ;;
            *\\"operation\\":\\"read\\"*)
              if [ -z "$clipboard_text" ]; then
                printf '{"event":"clipboard","requestId":"%s","clipboard":{"operation":"read","text":null}}\\n' "$request_id"
              else
                printf '{"event":"clipboard","requestId":"%s","clipboard":{"operation":"read","text":"%s"}}\\n' "$request_id" "$clipboard_text"
              fi
              ;;
            *shutdown*)
              printf '%s\\n' '{"event":"stopped"}'
              exit 0
              ;;
            *)
              exit 92
              ;;
          esac
        done
        """
    )
    let session = RustRuntimeSession(runtimeURL: runtimeURL)

    _ = try session.start(apkURL: apkURL, storageRootURL: storageRootURL)
    #expect(try session.readClipboard() == nil)
    try session.writeClipboard("ignored by fixture")
    #expect(try session.readClipboard() == "hello from Swift")
    try session.writeStorage("stored from Swift", at: "preferences/state.txt")
    #expect(try session.readStorage(at: "preferences/state.txt") == "stored from Swift")
    try session.deleteStorage(at: "preferences/state.txt")
    session.stop()
  }
}
