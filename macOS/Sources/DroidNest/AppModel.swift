import DroidNestCore
import Foundation
import UniformTypeIdentifiers

@MainActor
final class AppModel: ObservableObject {
  @Published private(set) var artifacts: [ApkArtifact] = []
  @Published var selectedArtifactID: ApkArtifact.ID?
  @Published var notice: String?
  @Published private(set) var isImporting = false
  @Published private(set) var runtimeViews: [ApkArtifact.ID: RuntimeViewNode] = [:]
  @Published private(set) var runtimeActivityInfos: [ApkArtifact.ID: RuntimeActivityInfo] = [:]

  let supportedContentTypes: [UTType] = [
    UTType(filenameExtension: "apk") ?? .data,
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
    guard isImporting == false else {
      return
    }

    do {
      let urls = try result.get()
      guard urls.isEmpty == false else {
        notice = "没有选择 APK 文件"
        return
      }
      startImport(urls, launchFirst: launchFirst)
    } catch {
      if (error as? CocoaError)?.code == .userCancelled {
        return
      }
      notice = error.localizedDescription
    }
  }

  func launch(_ artifact: ApkArtifact) {
    if isRuntimeRunning(for: artifact) {
      stopRuntime(for: artifact)
      notice = "已停止 \(artifact.displayName) 的运行时进程"
      return
    }

    do {
      let sessionInfo = try sessionCoordinator.start(for: artifact)
      runtimeViews[artifact.id] = sessionInfo.rootView
      runtimeActivityInfos[artifact.id] = sessionInfo.activity
      let usesDiagnosticView: Bool
      if case .diagnostic = sessionInfo.rootView {
        usesDiagnosticView = true
      } else {
        usesDiagnosticView = false
      }
      notice = usesDiagnosticView
        ? "\(artifact.displayName) 的 Activity 已进入 resumed，当前显示兼容性提示。"
        : "\(artifact.displayName) 的 Activity 已进入 resumed，基础 View 已显示。"
    } catch {
      runtimeViews[artifact.id] = .diagnostic(
        title: "Activity 暂不可运行",
        detail: error.localizedDescription,
        firstUnsupportedOperation: nil
      )
      runtimeActivityInfos.removeValue(forKey: artifact.id)
      notice = error.localizedDescription
    }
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

  func sendInput(_ input: RuntimeInputEvent, to artifactID: ApkArtifact.ID) {
    do {
      try sessionCoordinator.sendInput(input, to: artifactID)
    } catch {
      notice = error.localizedDescription
    }
  }

  func openArtifact(_ artifact: ApkArtifact) {
    selectedArtifactID = artifact.id
    if isRuntimeRunning(for: artifact) == false {
      launch(artifact)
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
      finishImport(outcome)
    }
  }

  private func finishImport(_ outcome: ImportOutcome) {
    isImporting = false
    let mergeResult = artifactStore.merge(outcome.artifacts, into: artifacts)
    for sourcePath in mergeResult.obsoleteSourcePaths {
      try? FileManager.default.removeItem(atPath: sourcePath)
    }
    if let importedArtifact = outcome.artifacts.first {
      artifacts = mergeResult.artifacts
      selectedArtifactID = artifacts.first {
        $0.packageInfo.packageName == importedArtifact.packageInfo.packageName
      }?.id
    }
    do {
      try artifactStore.save(artifacts)
      notice = outcome.notice
    } catch {
      notice = "\(outcome.notice)，安装记录暂未保存"
    }
    if outcome.launchFirst, let artifact = selectedArtifact {
      launch(artifact)
    }
  }

  private struct ImportOutcome: Sendable {
    let artifacts: [ApkArtifact]
    let failures: [String]
    let launchFirst: Bool

    var notice: String {
      if failures.isEmpty {
        return "已导入 \(artifacts.count) 个 APK 文件"
      }
      let firstFailure = failures.first ?? "无法解析该安装包。"
      if artifacts.isEmpty {
        return failures.count == 1
          ? firstFailure
          : "\(failures.count) 个文件未能导入：\(firstFailure)"
      }
      return "已导入 \(artifacts.count) 个 APK，\(failures.count) 个未能导入：\(firstFailure)"
    }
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
