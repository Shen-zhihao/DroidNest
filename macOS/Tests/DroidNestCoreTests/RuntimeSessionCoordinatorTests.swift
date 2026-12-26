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
        while IFS= read -r command; do
          case "$command" in
            *start_activity*)
              printf '%s\\n' '{"event":"activity","activity":{"className":"com.example.MainActivity","state":"created"}}'
              printf '%s\\n' '{"event":"view","view":{"type":"text","text":"Hello"}}'
              printf '%s\\n' '{"event":"activity","activity":{"className":"com.example.MainActivity","state":"started"}}'
              printf '%s\\n' '{"event":"activity","activity":{"className":"com.example.MainActivity","state":"resumed"}}'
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
    let coordinator = RuntimeSessionCoordinator(locator: locator)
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

    coordinator.stop(for: first.id)
    #expect(coordinator.isRunning(for: first.id) == false)
    #expect(coordinator.isRunning(for: second.id))
    coordinator.stopAll()
    #expect(coordinator.isRunning(for: second.id) == false)
  }
}
