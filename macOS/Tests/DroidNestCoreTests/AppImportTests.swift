import AppKit
import Combine
import DroidNestCore
import Foundation
import Testing

@testable import DroidNest

@Suite(.timeLimit(.minutes(1)))
@MainActor
struct AppImportTests {
  private struct Inspector: ApkPackageInspecting {
    func inspectApk(at url: URL) throws -> ApkPackageInfo {
      let packageName = url.lastPathComponent.hasSuffix("second.apk") ? "test.second" : "test.first"
      return ApkPackageInfo(
        packageName: packageName, versionCode: 1, versionName: "1", abis: [], permissions: [])
    }
  }

  private struct Fixture {
    let directory: TemporaryDirectory
    let coordinator: RuntimeSessionCoordinator
    let model: AppModel

    @MainActor
    init(badCatalog: Bool = false) throws {
      let dir = try TemporaryDirectory()
      directory = dir
      let runtime = try dir.writeExecutable(
        "runtime",
        script: """
          #!/bin/sh
          echo '{"event":"ready","data":{"package":{"packageName":"test.first","abis":[],"permissions":[]},"activity":{"className":"test.Main","dexVersion":"037","declaredMethodCount":1}}}'
          while IFS= read -r command; do
            case "$command" in
              *start_activity*)
                case "$2" in
                  *-blocked.apk)
                    echo '{"event":"error","error":{"code":"application_startup_failed"}}'
                    exit 0 ;;
                esac
                echo '{"event":"activity","activity":{"className":"test.Main","state":"created"}}'
                echo '{"event":"view","view":{"type":"text","text":"Ready"}}'
                echo '{"event":"activity","activity":{"className":"test.Main","state":"started"}}'
                echo '{"event":"activity","activity":{"className":"test.Main","state":"resumed"}}'
                ;;
              *input*)
                rid=$(printf '%s' "$command" | sed -n 's/.*"requestId":"\\([^"]*\\)".*/\\1/p')
                case "$command" in
                  *'"targetId":42,'*|*'"targetId":42}'*) handled=true ;;
                  *'"targetId":43,'*|*'"targetId":43}'*) handled=true; rid=stale ;;
                  *'"targetId":44,'*|*'"targetId":44}'*) echo '{"event":"error","error":{"code":"unsupported_opcode"}}'; continue ;;
                  *'"targetId":45,'*|*'"targetId":45}'*) echo '{"event":"ack","requestId":"'$rid'","ack":{"kind":"click","handled":true},"view":{"type":"text","text":"bad"},"error":{"code":"unsupported_opcode"}}'; continue ;;
                  *'"targetId":46,'*|*'"targetId":46}'*) echo '{"event":"ack","requestId":"'$rid'","ack":{"kind":"click"}}'; continue ;;
                  *'"targetId":47,'*|*'"targetId":47}'*) echo '{"event":"error","requestId":"'$rid'","error":{"code":"unsupported_opcode"}}'; continue ;;
                  *'"targetId":48,'*|*'"targetId":48}'*) exec /usr/bin/perl -e 'alarm 3; print "a" x 2097152' ;;
                  *) handled=false ;;
                esac
                printf '{"event":"ack","requestId":"%s","ack":{"kind":"click","handled":%s},"view":{"type":"text","text":"Changed"}}\\n' "$rid" "$handled"
                ;;
              *shutdown*) echo '{"event":"stopped"}'; exit 0 ;;
            esac
          done
          """)
      let locator = RuntimeExecutableLocator(environment: [
        RuntimeExecutableLocator.environmentKey: runtime.path
      ])
      coordinator = RuntimeSessionCoordinator(
        locator: locator, storageRootURL: dir.url.appendingPathComponent("storage"))
      model = AppModel(
        importer: ApkImporter(
          inspector: Inspector(), importsDirectory: dir.url.appendingPathComponent("Imports")),
        sessionCoordinator: coordinator,
        artifactStore: ApkArtifactStore(
          fileURL: badCatalog ? dir.url : dir.url.appendingPathComponent("apps.json")))
    }

    @MainActor
    func waitForImports() async throws {
      // The model clears this flag once the entire import queue has drained.
      // Use the suite's timeout so concurrent subprocess startups on CI do
      // not consume an arbitrary per-import polling deadline.
      for await importing in model.$isImporting.values {
        if !importing { break }
      }
      try Task.checkCancellation()
      try #require(!model.isImporting)
    }

    @MainActor
    func open(_ url: URL) {
      model.importPackages(from: .success([url]), launchFirst: true)
    }
  }

  @Test
  func reopeningRunningPackageKeepsTheExistingSession() async throws {
    let test = try Fixture()
    defer { test.coordinator.stopAll() }
    var presented: [UUID] = []
    test.model.showImportedActivity = { presented.append($0) }
    let url = try test.directory.writeFile("first.apk", contents: Data([1]))
    test.open(url)
    try await test.waitForImports()
    let first = try #require(test.model.selectedArtifact)
    #expect(test.coordinator.isRunning(for: first.id))
    test.open(url)
    try await test.waitForImports()
    #expect(test.coordinator.isRunning(for: first.id))
    #expect(test.model.artifacts == [first])
    #expect(presented == [first.id, first.id])
    #expect(test.model.runtimeView(for: first.id) == .text("Ready"))
  }

  @Test
  func invalidOpenDoesNotToggleAnUnrelatedSession() async throws {
    let test = try Fixture()
    defer { test.coordinator.stopAll() }
    test.open(try test.directory.writeFile("first.apk", contents: Data([1])))
    try await test.waitForImports()
    let first = try #require(test.model.selectedArtifact)
    test.open(test.directory.url.appendingPathComponent("missing.apk"))
    try await test.waitForImports()
    #expect(test.coordinator.isRunning(for: first.id))
    #expect(test.model.notice == ApkArtifactError.fileDoesNotExist.localizedDescription)
  }

  @Test
  func consecutiveOpenRequestsAndReplacementAffectOnlyTheirPackages() async throws {
    let test = try Fixture()
    defer { test.coordinator.stopAll() }
    var dismissed: [UUID] = []
    test.model.closeReplacedActivity = { dismissed.append($0) }
    let url = try test.directory.writeFile("first.apk", contents: Data([1]))
    let secondURL = try test.directory.writeFile("second.apk", contents: Data([2]))
    let delegate = DroidNestAppDelegate()
    let app = NSApplication.shared
    delegate.application(app, open: [url])
    #expect(delegate.application(app, openFile: secondURL.path))
    delegate.configureOpenHandler { urls in
      test.model.importPackages(from: .success(urls), launchFirst: true)
    }
    try await test.waitForImports()
    let first = try #require(test.model.artifacts.first)
    let second = try #require(
      test.model.artifacts.first { $0.packageInfo.packageName == "test.second" })
    #expect(test.coordinator.isRunning(for: first.id))
    #expect(test.coordinator.isRunning(for: second.id))
    try Data([3]).write(to: url)
    test.open(url)
    try await test.waitForImports()
    let updated = try #require(test.model.selectedArtifact)
    #expect(updated.id != first.id)
    #expect(test.model.artifacts.count == 2)
    #expect(!test.coordinator.isRunning(for: first.id))
    #expect(test.model.runtimeView(for: first.id) == nil)
    #expect(dismissed == [first.id])
    #expect(!FileManager.default.fileExists(atPath: first.sourcePath))
    #expect(test.coordinator.isRunning(for: updated.id))
    #expect(test.coordinator.isRunning(for: second.id))
  }

  @Test
  func catalogWriteFailureLeavesNoUnregisteredCopyOrSession() async throws {
    let test = try Fixture(badCatalog: true)
    defer { test.coordinator.stopAll() }
    let source = try test.directory.writeFile("first.apk", contents: Data([1]))
    test.open(source)
    try await test.waitForImports()
    #expect(test.model.artifacts.isEmpty)
    #expect(test.model.runtimeViews.isEmpty)
    #expect(FileManager.default.fileExists(atPath: source.path))
    let imports = test.directory.url.appendingPathComponent("Imports")
    #expect(try FileManager.default.contentsOfDirectory(atPath: imports.path).isEmpty)
  }

  @Test
  func failedUpdatePreservesTheInstalledCopyAndRunningSession() async throws {
    let test = try Fixture()
    defer { test.coordinator.stopAll() }
    let source = try test.directory.writeFile("first.apk", contents: Data([1]))
    test.open(source)
    try await test.waitForImports()
    let installed = try #require(test.model.selectedArtifact)
    let catalog = test.directory.url.appendingPathComponent("apps.json")
    let manager = FileManager.default
    try manager.moveItem(at: catalog, to: test.directory.url.appendingPathComponent("backup.json"))
    try manager.createDirectory(at: catalog, withIntermediateDirectories: false)
    try Data([2]).write(to: source)
    test.open(source)
    try await test.waitForImports()
    #expect(test.model.artifacts == [installed])
    #expect(test.coordinator.isRunning(for: installed.id))
    #expect(try Data(contentsOf: URL(fileURLWithPath: installed.sourcePath)) == Data([1]))
    let imports = test.directory.url.appendingPathComponent("Imports")
    #expect(try manager.contentsOfDirectory(atPath: imports.path).count == 1)
  }

  @Test
  func unlaunchedUpdatesDoNotReplaceInstalledCopies() async throws {
    let test = try Fixture()
    defer { test.coordinator.stopAll() }
    let first = try test.directory.writeFile("first.apk", contents: Data([1]))
    let second = try test.directory.writeFile("second.apk", contents: Data([2]))
    test.open(first)
    try await test.waitForImports()
    let installed = try #require(test.model.selectedArtifact)
    let update = try test.directory.writeFile("blocked.apk", contents: Data([3]))
    test.model.importPackages(from: .success([update]))
    try await test.waitForImports()
    #expect(test.model.artifacts == [installed])
    test.model.importPackages(from: .success([second, update]), launchFirst: true)
    try await test.waitForImports()
    #expect(test.model.artifacts.contains(installed))
    #expect(test.coordinator.isRunning(for: installed.id))
    #expect(FileManager.default.fileExists(atPath: installed.sourcePath))
  }

  @Test
  func unsupportedUpdateKeepsRunningVersionAndOtherImports() async throws {
    let test = try Fixture()
    defer { test.coordinator.stopAll() }
    let first = try test.directory.writeFile("first.apk", contents: Data([1]))
    test.open(first)
    try await test.waitForImports()
    let old = try #require(test.model.selectedArtifact)
    let blocked = try test.directory.writeFile("blocked.apk", contents: Data([2]))
    let second = try test.directory.writeFile("second.apk", contents: Data([3]))
    test.model.importPackages(from: .success([blocked, second]), launchFirst: true)
    try await test.waitForImports()
    #expect(test.model.artifacts.count == 2)
    #expect(test.model.artifacts.first == old)
    #expect(test.coordinator.isRunning(for: old.id))
    #expect(test.model.runtimeViews.count == 1)
    #expect(FileManager.default.fileExists(atPath: old.sourcePath))
    let stored = try ApkArtifactStore(
      fileURL: test.directory.url.appendingPathComponent("apps.json")
    ).load()
    #expect(stored == test.model.artifacts)
    let files = try FileManager.default.contentsOfDirectory(
      atPath: test.directory.url.appendingPathComponent("Imports").path)
    #expect(!files.contains { $0.hasSuffix("-blocked.apk") })
    #expect(test.model.notice?.contains("保留") == true)
  }

  @Test
  func batchReturningToInstalledContentKeepsItsOriginalSession() async throws {
    let test = try Fixture()
    defer { test.coordinator.stopAll() }
    let first = try test.directory.writeFile("first.apk", contents: Data([1]))
    test.open(first)
    try await test.waitForImports()
    let old = try #require(test.model.selectedArtifact)
    let update = try test.directory.writeFile("new.apk", contents: Data([2]))
    let second = try test.directory.writeFile("second.apk", contents: Data([3]))
    test.model.importPackages(from: .success([second, update, first]), launchFirst: true)
    try await test.waitForImports()
    #expect(test.model.artifacts.first == old)
    #expect(test.coordinator.isRunning(for: old.id))
    #expect(test.model.runtimeViews.count == 2)
  }

  @Test
  func queuedSuccessPreservesAnEarlierImportFailure() async throws {
    let test = try Fixture()
    defer { test.coordinator.stopAll() }
    let second = try test.directory.writeFile("second.apk", contents: Data([2]))
    test.open(test.directory.url.appendingPathComponent("missing.apk"))
    test.open(second)
    try await test.waitForImports()
    #expect(test.model.runtimeViews.count == 1)
    #expect(
      test.model.notice?.contains(ApkArtifactError.fileDoesNotExist.localizedDescription) == true)
  }

  @Test
  func clickTargetsSurviveEncodingAndRefreshOnlyTheirSession() async throws {
    let test = try Fixture()
    defer { test.coordinator.stopAll() }
    let decoder = JSONDecoder()
    let button = try decoder.decode(
      RuntimeViewNode.self, from: Data(#"{"type":"button","text":"Tap","targetId":42}"#.utf8))
    struct EncodedTarget: Decodable { let targetId: UInt32? }
    let encoded = try decoder.decode(EncodedTarget.self, from: JSONEncoder().encode(button))
    #expect(encoded.targetId == 42)
    let click = try decoder.decode(
      RuntimeInputEvent.self, from: Data(#"{"kind":"click","targetId":42,"modifiers":[]}"#.utf8))
    test.open(try test.directory.writeFile("first.apk", contents: Data([1])))
    test.open(try test.directory.writeFile("second.apk", contents: Data([2])))
    try await test.waitForImports()
    let first = try #require(test.model.artifacts.first)
    let second = try #require(test.model.artifacts.last)
    test.model.sendInput(click, to: first.id)
    #expect(test.model.runtimeView(for: first.id) == .text("Changed"))
    #expect(test.coordinator.info(for: first.id)?.rootView == .text("Changed"))
    #expect(test.model.runtimeView(for: second.id) == .text("Ready"))
    let stale = try decoder.decode(
      RuntimeInputEvent.self, from: Data(#"{"kind":"click","targetId":43,"modifiers":[]}"#.utf8))
    let malformed = (44...46).map { RuntimeInputEvent(kind: "click", targetID: UInt32($0)) }
    for invalid in [stale, RuntimeInputEvent(kind: "click")] + malformed {
      #expect(throws: RustRuntimeSessionError.invalidResponse) {
        try test.coordinator.sendInput(invalid, to: second.id)
      }
    }
    #expect(test.coordinator.info(for: second.id)?.rootView == .text("Ready"))
  }

  @Test(arguments: [UInt32(47), UInt32(48)])
  func callbackFailureOrOversizedResponseClearsOnlyTheAffectedSession(targetID: UInt32) async throws
  {
    let test = try Fixture()
    defer { test.coordinator.stopAll() }
    test.open(try test.directory.writeFile("first.apk", contents: Data([1])))
    test.open(try test.directory.writeFile("second.apk", contents: Data([2])))
    try await test.waitForImports()
    let first = try #require(test.model.artifacts.first)
    let second = try #require(test.model.artifacts.last)
    test.model.sendInput(RuntimeInputEvent(kind: "click", targetID: targetID), to: first.id)
    #expect(!test.coordinator.isRunning(for: first.id))
    #expect(test.coordinator.info(for: first.id) == nil)
    #expect(test.model.runtimeActivityInfo(for: first.id) == nil)
    guard case .diagnostic(_, let message, _) = test.model.runtimeView(for: first.id) else {
      Issue.record("Expected a restart prompt")
      return
    }
    #expect(message.contains("重新启动"))
    #expect(test.coordinator.isRunning(for: second.id))
  }

  @Test
  func bothImageSpellingsDecodeAndEncodingUsesTheWireFormat() throws {
    for key in ["systemName", "system_name"] {
      let data = Data("{\"type\":\"image\",\"\(key)\":\"photo\"}".utf8)
      let node = try JSONDecoder().decode(RuntimeViewNode.self, from: data)
      #expect(node == .image("photo"))
      #expect(
        String(decoding: try JSONEncoder().encode(node), as: UTF8.self).contains("systemName"))
    }
  }
}
