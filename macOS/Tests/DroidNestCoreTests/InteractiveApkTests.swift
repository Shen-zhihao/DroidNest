import AppKit
import DroidNestCore
import Testing

@testable import DroidNest

// Opt in with the two Gradle-built samples and a specific runtime binary.
// Use the same model input path as both SwiftUI windows without activating them.
@MainActor
struct InteractiveApkTests {
  @Test(
    .enabled(
      if: ["DROIDNEST_RUNTIME_PATH", "DROIDNEST_VIEWS_APK", "DROIDNEST_COMPOSE_APK"].allSatisfy {
        ProcessInfo.processInfo.environment[$0]?.isEmpty == false
      }))
  func twoSessionsDispatchIntoTheirOwnApks() async throws {
    let directory = try TemporaryDirectory()
    let sessions = RuntimeSessionCoordinator(
      storageRootURL: directory.url.appendingPathComponent("data"))
    defer { sessions.stopAll() }
    let model = AppModel(
      importer: ApkImporter(
        inspector: RustRuntimeInspector(),
        importsDirectory: directory.url.appendingPathComponent("Imports")),
      sessionCoordinator: sessions,
      artifactStore: ApkArtifactStore(fileURL: directory.url.appendingPathComponent("catalog.json"))
    )
    let delegate = DroidNestAppDelegate()
    let env = ProcessInfo.processInfo.environment
    for key in ["DROIDNEST_COMPOSE_APK", "DROIDNEST_VIEWS_APK"] {
      let path = try #require(env[key])
      delegate.application(NSApplication.shared, open: [URL(fileURLWithPath: path)])
    }
    delegate.configureOpenHandler { model.importPackages(from: .success($0), launchFirst: true) }
    let deadline = ContinuousClock.now.advanced(by: .seconds(15))
    while model.isImporting && ContinuousClock.now < deadline {
      try await Task.sleep(for: .milliseconds(10))
    }
    try #require(!model.isImporting)
    let compose = try #require(
      model.artifacts.first { $0.packageInfo.packageName == "dev.droidnest.sample" })
    let java = try #require(
      model.artifacts.first { $0.packageInfo.packageName == "dev.droidnest.views" })
    let original = try #require(model.runtimeView(for: java.id))
    let initial = try #require(model.runtimeView(for: compose.id))
    guard case .column(let start, _, _) = original,
      case .button("Continue", let javaID?) = start.last
    else {
      Issue.record("Missing Java button")
      return
    }
    model.sendInput(RuntimeInputEvent(kind: "click", targetID: javaID), to: java.id)
    guard case .column(let children, _, _) = model.runtimeView(for: java.id),
      children.first == .text("Ready"), case .button("Back", .some) = children.last
    else {
      Issue.record("Java listener did not update the captured TextView and Button")
      return
    }
    #expect(model.runtimeView(for: compose.id) == initial)
    model.sendInput(RuntimeInputEvent(kind: "click", targetID: javaID), to: java.id)
    #expect(model.runtimeView(for: java.id) == original)

    let first = try composeTarget(in: initial, status: "Ready", label: "Continue")
    model.sendInput(RuntimeInputEvent(kind: "click", targetID: first), to: compose.id)
    let done = try #require(model.runtimeView(for: compose.id))
    let next = try composeTarget(in: done, status: "Done", label: "Reset")
    #expect(next != first)
    model.sendInput(RuntimeInputEvent(kind: "click", targetID: first), to: compose.id)
    #expect(model.runtimeView(for: compose.id) == done)
    let details = try composeTarget(in: done, status: "Done", label: "Details")
    #expect(details != next)
    model.sendInput(RuntimeInputEvent(kind: "click", targetID: details), to: compose.id)
    let expanded = try #require(model.runtimeView(for: compose.id))
    let reset = try composeTarget(in: expanded, status: "Completed", label: "Reset")
    _ = try composeTarget(in: expanded, status: "Completed", label: "Hide")
    model.sendInput(RuntimeInputEvent(kind: "click", targetID: reset), to: compose.id)
    let restored = try #require(sessions.info(for: compose.id)?.rootView)
    let restoredTarget = try composeTarget(in: restored, status: "Ready", label: "Continue")
    #expect(restoredTarget != next)
    model.sendInput(RuntimeInputEvent(kind: "click", targetID: restoredTarget), to: compose.id)
    let reopened = try #require(model.runtimeView(for: compose.id))
    _ = try composeTarget(in: reopened, status: "Done", label: "Details")
    #expect(model.runtimeView(for: java.id) == original)
  }

  private func composeTarget(in root: RuntimeViewNode, status: String, label: String) throws
    -> UInt32
  {
    guard case .layout(.column(let nodes, _, _), _, _, _) = root,
      case .row(let row, _, _) = nodes.last,
      row.first == .text(status),
      case .button(_, let id?) = row.first(where: { node in
        if case .button(let text, _) = node { return text == label }
        return false
      })
    else { throw RustRuntimeSessionError.invalidResponse }
    return id
  }
}

@MainActor
struct JniCounterTests {
  @Test(
    .enabled(
      if: ["DROIDNEST_RUNTIME_PATH", "DROIDNEST_JNI_APK"].allSatisfy {
        ProcessInfo.processInfo.environment[$0]?.isEmpty == false
      }))
  func opensCounterFromTheFileHandlerAndUpdatesItInPlace() async throws {
    try await withSample("DROIDNEST_JNI_APK") { model, artifact, sessions in
      #expect(artifact.packageInfo.packageName == "dev.droidnest.counter")
      var expected = 13
      for delta in [7, -7, -7, -7, 7] {
        guard case .column(let nodes, _, _) = model.runtimeView(for: artifact.id),
          nodes.count == 3, case .row(let buttons, _, _) = nodes[2],
          buttons.count == 2, case .button(let label, let target?) = buttons[delta > 0 ? 1 : 0]
        else { throw RustRuntimeSessionError.invalidResponse }
        #expect(nodes[1] == .text(String(expected)))
        #expect(label == (delta > 0 ? "+7" : "-7"))
        model.sendInput(RuntimeInputEvent(kind: "click", targetID: target), to: artifact.id)
        expected += delta
        guard case .column(let updated, _, _) = sessions.info(for: artifact.id)?.rootView,
          updated.count == 3
        else { throw RustRuntimeSessionError.invalidResponse }
        #expect(updated[1] == .text(String(expected)))
      }
    }
  }

  @Test(
    .enabled(
      if: ["DROIDNEST_RUNTIME_PATH", "DROIDNEST_STRINGS_APK"].allSatisfy {
        ProcessInfo.processInfo.environment[$0]?.isEmpty == false
      }))
  func sendsUnicodeThroughNativeStringCallsAndBackToTheWindow() async throws {
    try await withSample("DROIDNEST_STRINGS_APK") { model, artifact, sessions in
      #expect(artifact.packageInfo.packageName == "dev.droidnest.strings")
      for expanded in [false, true, false] {
        guard case .column(let nodes, _, _) = model.runtimeView(for: artifact.id),
          nodes.count == 4, case .row(let sizes, _, _) = nodes[2],
          case .button(let label, let id?) = nodes[3]
        else { throw RustRuntimeSessionError.invalidResponse }
        #expect(nodes[0] == .text("JNI · Strings"))
        #expect(nodes[1] == .text(expanded ? "你好 🌱 DroidNest" : "你好 🌱"))
        #expect(
          sizes == [
            .text("UTF-16"), .text(expanded ? "15" : "5"), .text("MUTF-8"),
            .text(expanded ? "23" : "13"),
          ])
        #expect(label == (expanded ? "Show less" : "Show more"))
        #expect(sessions.info(for: artifact.id)?.rootView == model.runtimeView(for: artifact.id))
        model.sendInput(RuntimeInputEvent(kind: "click", targetID: id), to: artifact.id)
      }
    }
  }

  private func withSample(
    _ key: String, check: (AppModel, ApkArtifact, RuntimeSessionCoordinator) throws -> Void
  ) async throws {
    let directory = try TemporaryDirectory()
    let sessions = RuntimeSessionCoordinator(
      storageRootURL: directory.url.appendingPathComponent("data"))
    defer { sessions.stopAll() }
    let model = AppModel(
      importer: ApkImporter(
        inspector: RustRuntimeInspector(),
        importsDirectory: directory.url.appendingPathComponent("Imports")),
      sessionCoordinator: sessions,
      artifactStore: ApkArtifactStore(fileURL: directory.url.appendingPathComponent("catalog.json"))
    )
    let delegate = DroidNestAppDelegate()
    let path = try #require(ProcessInfo.processInfo.environment[key])
    delegate.configureOpenHandler { model.importPackages(from: .success($0), launchFirst: true) }
    #expect(delegate.application(NSApplication.shared, openFile: path))
    let deadline = ContinuousClock.now.advanced(by: .seconds(15))
    while model.isImporting && ContinuousClock.now < deadline {
      try await Task.sleep(for: .milliseconds(10))
    }
    try #require(!model.isImporting)
    let artifact = try #require(model.selectedArtifact)
    try check(model, artifact, sessions)
  }
}
