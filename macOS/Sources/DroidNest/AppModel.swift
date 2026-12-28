import DroidNestCore
import Foundation
import UniformTypeIdentifiers

@MainActor
final class AppModel: ObservableObject {
  @Published private(set) var artifacts: [ApkArtifact] = []
  @Published var selectedArtifactID: ApkArtifact.ID?
  @Published var notice: String?
  @Published private(set) var isImporting = false
  @Published private var pendingStarts: [ApkArtifact.ID: UUID] = [:]
  var starting: Set<ApkArtifact.ID> { Set(pendingStarts.keys) }
  @Published private(set) var runtimeViews: [ApkArtifact.ID: RuntimeViewNode] = [:]
  @Published private(set) var runtimeActivityInfos: [ApkArtifact.ID: RuntimeActivityInfo] = [:]

  var showImportedActivity: ((ApkArtifact.ID) -> Void)?
  var closeReplacedActivity: ((ApkArtifact.ID) -> Void)?
  private var importFailures: [String] = []
  private var pendingImports: [(urls: [URL], launchFirst: Bool)] = []

  let supportedContentTypes: [UTType] = [
    UTType(filenameExtension: "apk") ?? .data
  ]

  private let importer: ApkImporter
  private let sessionCoordinator: RuntimeSessionCoordinator
  private let artifactStore: ApkArtifactStore

  init(
    importer: ApkImporter? = nil,
    sessionCoordinator: RuntimeSessionCoordinator? = nil,
    artifactStore: ApkArtifactStore? = nil
  ) {
    let resolvedArtifactStore = artifactStore ?? Self.defaultArtifactStore()
    self.artifactStore = resolvedArtifactStore
    self.importer =
      importer
      ?? ApkImporter(
        inspector: RustRuntimeInspector(),
        importsDirectory: Self.defaultImportsDirectory()
      )
    self.sessionCoordinator = sessionCoordinator ?? RuntimeSessionCoordinator()
    do {
      self.artifacts = try resolvedArtifactStore.load().filter {
        FileManager.default.fileExists(atPath: $0.sourcePath)
      }
      self.selectedArtifactID = self.artifacts.first?.id
    } catch {
      self.artifacts = []
      self.notice = error.localizedDescription
    }
  }

  var selectedArtifact: ApkArtifact? {
    guard let selectedArtifactID else {
      return nil
    }
    return artifacts.first { $0.id == selectedArtifactID }
  }

  func importPackages(from result: Result<[URL], Error>) {
    importPackages(from: result, launchFirst: false)
  }

  func importPackages(from result: Result<[URL], Error>, launchFirst: Bool) {
    do {
      let urls = try result.get()
      guard urls.isEmpty == false else {
        notice = "没有选择 APK 文件"
        return
      }
      if isImporting {
        pendingImports.append((urls, launchFirst))
      } else {
        startImport(urls, launchFirst: launchFirst)
      }
    } catch {
      if (error as? CocoaError)?.code == .userCancelled {
        return
      }
      notice = error.localizedDescription
    }
  }

  func frameAccess(for id: ApkArtifact.ID) -> FrameSessionAccess? {
    guard case .frame = runtimeViews[id] else { return nil }
    return sessionCoordinator.frameAccess(for: id)
  }

  func changeNetworkMode(
    for id: ApkArtifact.ID, from session: FrameSessionAccess, to mode: RuntimeNetworkMode
  ) async {
    guard !Task.isCancelled, session.mode != mode, frameAccess(for: id) == session,
      let artifact = artifacts.first(where: { $0.id == id })
    else { return }
    await start(artifact, networkMode: mode)
  }

  func launch(_ artifact: ApkArtifact) async {
    guard !Task.isCancelled, pendingStarts[artifact.id] == nil else { return }
    if isRuntimeRunning(for: artifact) {
      stopRuntime(for: artifact)
      notice = "已停止 \(artifact.displayName) 的运行时进程"
      return
    }
    await start(artifact, networkMode: .offline)
  }

  private func start(_ artifact: ApkArtifact, networkMode: RuntimeNetworkMode) async {
    stopRuntime(for: artifact)
    // A window may close and reopen for the same APK before the old handshake returns.
    let startID = UUID()
    pendingStarts[artifact.id] = startID
    defer {
      if pendingStarts[artifact.id] == startID { pendingStarts.removeValue(forKey: artifact.id) }
    }
    do {
      notice = "正在启动 \(artifact.displayName)…"
      let sessionInfo = try await sessionCoordinator.startInBackground(
        for: artifact, networkMode: networkMode)
      guard pendingStarts[artifact.id] == startID else { return }
      try Task.checkCancellation()
      display(sessionInfo, for: artifact)
    } catch {
      guard pendingStarts[artifact.id] == startID else { return }
      if error is CancellationError || Task.isCancelled {
        stopRuntime(for: artifact)
        return
      }
      guard artifacts.contains(where: { $0.id == artifact.id }) else { return }
      runtimeViews[artifact.id] = .diagnostic(
        title: "Activity 暂不可运行",
        detail: error.localizedDescription,
        firstUnsupportedOperation: nil
      )
      runtimeActivityInfos.removeValue(forKey: artifact.id)
      notice = error.localizedDescription
    }
  }

  private func display(_ sessionInfo: RustRuntimeSessionInfo, for artifact: ApkArtifact) {
    runtimeViews[artifact.id] = sessionInfo.rootView
    runtimeActivityInfos[artifact.id] = sessionInfo.activity
    let usesDiagnosticView: Bool
    if case .diagnostic = sessionInfo.rootView {
      usesDiagnosticView = true
    } else {
      usesDiagnosticView = false
    }
    notice =
      usesDiagnosticView
      ? "\(artifact.displayName) 的 Activity 已进入 resumed，当前显示兼容性提示。"
      : "已打开 \(artifact.displayName)"
  }

  func isRuntimeRunning(for artifact: ApkArtifact) -> Bool {
    sessionCoordinator.isRunning(for: artifact.id)
  }

  func runtimeView(for artifactID: ApkArtifact.ID) -> RuntimeViewNode? {
    runtimeViews[artifactID]
  }

  func runtimeActivityInfo(for artifactID: ApkArtifact.ID) -> RuntimeActivityInfo? {
    runtimeActivityInfos[artifactID]
  }

  func closeActivity(_ id: UUID) {
    guard let artifact = artifacts.first(where: { $0.id == id }) else { return }
    stopRuntime(for: artifact)
  }

  func sendInput(
    _ input: RuntimeInputEvent, to artifactID: ApkArtifact.ID,
    from source: FrameSessionAccess? = nil
  ) {
    guard let view = runtimeViews[artifactID] else { return }
    if case .frame = view {
      guard input.kind == "tap" || input.kind == "keyDown" || input.kind == "refresh"
      else { return }
      sessionCoordinator.enqueueFrameInput(input, to: artifactID, from: source) {
        [weak self] result in
        guard let self else { return }
        switch result {
        case .success(let view):
          if let view { self.runtimeViews[artifactID] = view }
        case .failure(let error):
          self.runtimeActivityInfos.removeValue(forKey: artifactID)
          self.runtimeViews[artifactID] = .diagnostic(
            title: "应用交互已停止", detail: "无法完成这次操作，请重新启动应用。", firstUnsupportedOperation: nil)
          self.notice = error.localizedDescription
        }
      }
      return
    }
    guard source == nil, input.kind != "refresh" else { return }
    do {
      if let updated = try sessionCoordinator.sendInput(input, to: artifactID) {
        runtimeViews[artifactID] = updated
      }
    } catch {
      if runtimeActivityInfos[artifactID] != nil, !sessionCoordinator.isRunning(for: artifactID) {
        runtimeActivityInfos.removeValue(forKey: artifactID)
        runtimeViews[artifactID] = .diagnostic(
          title: "应用交互已停止", detail: "无法完成这次操作，请重新启动应用。", firstUnsupportedOperation: nil)
      }
      notice = error.localizedDescription
    }
  }

  func openArtifact(_ artifact: ApkArtifact) async {
    selectedArtifactID = artifact.id
    if isRuntimeRunning(for: artifact) == false {
      await launch(artifact)
    }
  }

  func removeArtifact(_ artifact: ApkArtifact) {
    stopRuntime(for: artifact)
    artifacts.removeAll { $0.id == artifact.id }
    try? FileManager.default.removeItem(atPath: artifact.sourcePath)
    selectedArtifactID = artifacts.first?.id
    do {
      try artifactStore.save(artifacts)
      notice = "已移除 \(artifact.displayName)"
    } catch {
      notice = "已移除 \(artifact.displayName)，安装记录暂未保存"
    }
  }

  private func stopRuntime(for artifact: ApkArtifact) {
    if pendingStarts.removeValue(forKey: artifact.id) != nil,
      notice == "正在启动 \(artifact.displayName)…"
    {
      notice = nil
    }
    sessionCoordinator.stop(for: artifact.id)
    runtimeViews.removeValue(forKey: artifact.id)
    runtimeActivityInfos.removeValue(forKey: artifact.id)
  }

  private func startImport(_ urls: [URL], launchFirst: Bool) {
    isImporting = true
    notice = "正在解析 \(urls.count) 个 APK 文件…"
    let importer = self.importer
    Task {
      let outcome = await Task.detached(priority: .userInitiated) {
        Self.importPackages(urls, using: importer, launchFirst: launchFirst)
      }.value
      await finishImport(outcome)
    }
  }

  private func finishImport(_ outcome: ImportOutcome) async {
    importFailures.append(contentsOf: outcome.failures)
    defer {
      if pendingImports.isEmpty {
        if let failure = importFailures.first {
          notice = importFailures.count == 1 ? failure : "有 \(importFailures.count) 项未完成。\(failure)"
          importFailures.removeAll()
        }
        isImporting = false
      } else {
        let next = pendingImports.removeFirst()
        startImport(next.urls, launchFirst: next.launchFirst)
      }
    }
    guard let first = outcome.artifacts.first else { return }
    let package = first.packageInfo.packageName
    var incoming = outcome.artifacts
    var merged = artifactStore.merge(incoming, into: artifacts)
    // Only the first requested app may execute. Keep any other installed
    // version until the user opens its replacement as the launch target.
    let unverified = Set(
      artifacts.compactMap { old -> String? in
        let name = old.packageInfo.packageName
        guard !(outcome.launchFirst && name == package),
          merged.artifacts.contains(where: { $0.packageInfo.packageName == name && $0.id != old.id }
          )
        else { return nil }
        return name
      })
    if !unverified.isEmpty {
      let skipped = incoming.filter { unverified.contains($0.packageInfo.packageName) }
      discardCopies(skipped.map(\.sourcePath))
      incoming.removeAll { unverified.contains($0.packageInfo.packageName) }
      importFailures.append("已保留原版本。请单独打开新版 APK 以验证更新。")
      guard !incoming.isEmpty else { return }
      merged = artifactStore.merge(incoming, into: artifacts)
    }
    var target = merged.artifacts.first { $0.packageInfo.packageName == package }
    var prepared: RustRuntimeSessionInfo?

    // Only the requested launch target may execute. Keep the old session and
    // its APK intact while the replacement starts under its own artifact ID.
    if outcome.launchFirst, let candidate = target,
      let installed = artifacts.first(where: { $0.packageInfo.packageName == package }),
      installed.id != candidate.id
    {
      do {
        let original = artifacts
        let info = try await sessionCoordinator.startInBackground(for: candidate)
        guard artifacts == original else {
          sessionCoordinator.stop(for: candidate.id)
          discardCopies(incoming.map(\.sourcePath))
          importFailures.append("应用列表已变化，请重新打开安装包。")
          return
        }
        if !info.rootView.hasVisibleContent {
          throw RustRuntimeSessionError.rejected(code: "view_missing")
        }
        prepared = info
      } catch {
        sessionCoordinator.stop(for: candidate.id)
        importFailures.append("已保留 \(installed.displayName) 的原版本。\(error.localizedDescription)")
        discardCopies(incoming.filter { $0.packageInfo.packageName == package }.map(\.sourcePath))
        incoming.removeAll { $0.packageInfo.packageName == package }
        guard !incoming.isEmpty else { return }
        merged = artifactStore.merge(incoming, into: artifacts)
        target = nil
      }
    }

    do {
      try artifactStore.save(merged.artifacts)
    } catch {
      if prepared != nil, let target { sessionCoordinator.stop(for: target.id) }
      importFailures.append("无法保存安装记录，请稍后重试。")
      discardCopies(incoming.map(\.sourcePath))
      return
    }
    let retained = Set(merged.artifacts.map(\.id))
    for previous in artifacts where !retained.contains(previous.id) {
      stopRuntime(for: previous)
      closeReplacedActivity?(previous.id)
    }
    discardCopies(merged.obsoleteSourcePaths)
    artifacts = merged.artifacts
    notice = "已导入 \(incoming.count) 个 APK 文件"
    guard let target else { return }
    selectedArtifactID = target.id
    if outcome.launchFirst {
      if let prepared {
        display(prepared, for: target)
      } else {
        await openArtifact(target)
        if !isRuntimeRunning(for: target), let notice {
          importFailures.append(notice)
        }
      }
      if runtimeViews[target.id] != nil { showImportedActivity?(target.id) }
    }
  }

  private func discardCopies(_ paths: [String]) {
    for path in paths {
      do {
        try FileManager.default.removeItem(atPath: path)
      } catch {
        importFailures.append("无法清理多余的安装包副本。")
      }
    }
  }

  private struct ImportOutcome: Sendable {
    let artifacts: [ApkArtifact]
    let failures: [String]
    let launchFirst: Bool
  }

  private nonisolated static func importPackages(
    _ urls: [URL],
    using importer: ApkImporter,
    launchFirst: Bool
  ) -> ImportOutcome {
    var artifacts: [ApkArtifact] = []
    var failures: [String] = []
    for url in urls {
      do {
        artifacts.append(try importer.importPackage(from: url))
      } catch {
        failures.append(error.localizedDescription)
      }
    }
    return ImportOutcome(
      artifacts: artifacts,
      failures: failures,
      launchFirst: launchFirst
    )
  }

  private static func defaultImportsDirectory() -> URL {
    defaultApplicationDirectory().appendingPathComponent(
      "DroidNest/Imports", isDirectory: true)
  }

  private static func defaultArtifactStore() -> ApkArtifactStore {
    ApkArtifactStore(
      fileURL: defaultApplicationDirectory()
        .appendingPathComponent("DroidNest/installed-apps.json")
    )
  }

  private static func defaultApplicationDirectory() -> URL {
    FileManager.default.urls(
      for: .applicationSupportDirectory,
      in: .userDomainMask
    ).first
      ?? FileManager.default.homeDirectoryForCurrentUser
      .appendingPathComponent("Library/Application Support", isDirectory: true)
  }
}
