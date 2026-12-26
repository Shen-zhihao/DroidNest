import Foundation
import Testing

@testable import DroidNestCore

@MainActor
struct RuntimeSessionCoordinatorTests {
  @Test
  func keepsIndependentSessionsForTwoArtifacts() throws {
    let directory = try TemporaryDirectory()
    let runtimeURL = try directory.writeExecutable(
      "runtime",
      script: """
        #!/bin/sh
        printf '%s\\n' '{"event":"ready","data":{"package":{"packageName":"com.example.demo","versionCode":1,"versionName":"1","abis":[],"permissions":[]},"activity":{"className":"com.example.MainActivity","dexVersion":"035","declaredMethodCount":1,"onCreateCodeUnits":1}}}'
        clipboard_text=""
        storage_text=""
        while IFS= read -r command; do
          request_id=$(printf '%s' "$command" | sed -n 's/.*"requestId":"\\([^\"]*\\)".*/\\1/p')
          case "$command" in
            *start_activity*)
              printf '%s\\n' '{"event":"activity","activity":{"className":"com.example.MainActivity","state":"created"}}'
              printf '%s\\n' '{"event":"view","view":{"type":"text","text":"Hello"}}'
              printf '%s\\n' '{"event":"activity","activity":{"className":"com.example.MainActivity","state":"started"}}'
              printf '%s\\n' '{"event":"activity","activity":{"className":"com.example.MainActivity","state":"resumed"}}'
              ;;
            *storage*write*)
              storage_text=$(printf '%s' "$command" | sed -n 's/.*"text":"\\([^\"]*\\)".*/\\1/p')
              storage_path=$(printf '%s' "$command" | sed -n 's/.*"path":"\\([^\"]*\\)".*/\\1/p')
              printf '{"event":"storage","requestId":"%s","storage":{"operation":"write","path":"%s","text":null}}\\n' "$request_id" "$storage_path"
              ;;
            *storage*read*)
              storage_path=$(printf '%s' "$command" | sed -n 's/.*"path":"\\([^\"]*\\)".*/\\1/p')
              printf '{"event":"storage","requestId":"%s","storage":{"operation":"read","path":"%s","text":"%s"}}\\n' "$request_id" "$storage_path" "$storage_text"
              ;;
            *operation*write*)
              clipboard_text=$(printf '%s' "$command" | sed -n 's/.*"text":"\\([^\"]*\\)".*/\\1/p')
              printf '{"event":"clipboard","requestId":"%s","clipboard":{"operation":"write","text":"%s"}}\\n' "$request_id" "$clipboard_text"
              ;;
            *operation*read*)
              printf '{"event":"clipboard","requestId":"%s","clipboard":{"operation":"read","text":"%s"}}\\n' "$request_id" "$clipboard_text"
              ;;
            *shutdown*)
              printf '%s\\n' '{"event":"stopped"}'
              exit 0
              ;;
          esac
        done
        """
    )
    let locator = RuntimeExecutableLocator(
      environment: [RuntimeExecutableLocator.environmentKey: runtimeURL.path],
      executableURL: directory.url.appendingPathComponent("DroidNest"),
      bundleURL: nil,
      currentDirectoryURL: directory.url
    )
    let coordinator = RuntimeSessionCoordinator(
      locator: locator,
      storageRootURL: directory.url.appendingPathComponent("app-data", isDirectory: true)
    )
    let packageURL = try directory.writeFile("first.apk", contents: Data("apk".utf8))
    let first = ApkArtifact(
      sourcePath: packageURL.path,
      fileName: "first.apk",
      byteCount: 3,
      packageInfo: ApkPackageInfo(
        packageName: "com.example.first",
        versionCode: 1,
        versionName: "1",
        abis: [],
        permissions: []
      )
    )
    let second = ApkArtifact(
      sourcePath: packageURL.path,
      fileName: "second.apk",
      byteCount: 3,
      packageInfo: ApkPackageInfo(
        packageName: "com.example.second",
        versionCode: 1,
        versionName: "1",
        abis: [],
        permissions: []
      )
    )

    _ = try coordinator.start(for: first)
    _ = try coordinator.start(for: second)

    #expect(coordinator.isRunning(for: first.id))
    #expect(coordinator.isRunning(for: second.id))
    #expect(coordinator.info(for: first.id)?.activity.className == "com.example.MainActivity")
    try coordinator.writeClipboard("first session", to: first.id)
    try coordinator.writeClipboard("second session", to: second.id)
    #expect(try coordinator.readClipboard(from: first.id) == "first session")
    #expect(try coordinator.readClipboard(from: second.id) == "second session")
    try coordinator.writeStorage("first storage", at: "state.txt", to: first.id)
    try coordinator.writeStorage("second storage", at: "state.txt", to: second.id)
    #expect(try coordinator.readStorage(at: "state.txt", from: first.id) == "first storage")
    #expect(try coordinator.readStorage(at: "state.txt", from: second.id) == "second storage")

    coordinator.stop(for: first.id)
    #expect(coordinator.isRunning(for: first.id) == false)
    #expect(coordinator.isRunning(for: second.id))
    coordinator.stopAll()
    #expect(coordinator.isRunning(for: second.id) == false)
  }
}
