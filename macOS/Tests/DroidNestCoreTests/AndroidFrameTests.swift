import AppKit
import DroidNestCore
import Testing

@testable import DroidNest

@MainActor
struct AndroidFrameTests {
  @Test(.enabled(if: ProcessInfo.processInfo.environment["DROIDNEST_ENGINE_RUNTIME"] != nil))
  func openAndInteractWithOriginalApk() async throws {
    let env = ProcessInfo.processInfo.environment
    let runtime = try #require(env["DROIDNEST_ENGINE_RUNTIME"])
    let url = URL(fileURLWithPath: try #require(env["DROIDNEST_AIRHAND_APK"]))
    let directory = try TemporaryDirectory()
    let sessions = RuntimeSessionCoordinator(
      locator: RuntimeExecutableLocator(environment: ["DROIDNEST_RUNTIME_PATH": runtime]),
      storageRootURL: directory.url.appendingPathComponent("appdata"))
    defer { sessions.stopAll() }
    let model = AppModel(
      importer: ApkImporter(
        inspector: RustRuntimeInspector(),
        importsDirectory: directory.url.appendingPathComponent("imports")),
      sessionCoordinator: sessions,
      artifactStore: ApkArtifactStore(fileURL: directory.url.appendingPathComponent("catalog.json"))
    )
    let delegate = DroidNestAppDelegate()
    delegate.configureOpenHandler { model.importPackages(from: .success($0), launchFirst: true) }
    var startupTicks = 0
    func open() async throws {
      delegate.application(NSApplication.shared, open: [url])
      let deadline = ContinuousClock.now.advanced(by: .seconds(90))
      while model.isImporting && ContinuousClock.now < deadline {
        if !model.starting.isEmpty { startupTicks += 1 }
        try await Task.sleep(for: .milliseconds(25))
      }
      try #require(!model.isImporting)
    }
    try await open()
    #expect(startupTicks > 2)
    let app = try #require(model.artifacts.first)
    try #require(model.isRuntimeRunning(for: app), "No running Activity")
    let before = try #require(model.runtimeView(for: app.id))
    guard case .frame(1, 400, 760, _) = before else {
      Issue.record("Expected the first phone frame")
      return
    }
    model.sendInput(RuntimeInputEvent(kind: "tap", x: 200, y: 530), to: app.id)
    let after = try #require(model.runtimeView(for: app.id))
    #expect(after != before)
    try await open()
    #expect(model.artifacts.count == 1)
    #expect(model.runtimeView(for: app.id) == after)
  }
}
