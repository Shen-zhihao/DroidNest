import DroidNestCore
import Foundation
import UniformTypeIdentifiers

@MainActor
final class AppModel: ObservableObject {
  @Published private(set) var artifacts: [ApkArtifact] = []
  @Published var selectedArtifactID: ApkArtifact.ID?
  @Published var notice: String?
  @Published private(set) var isImporting = false
  @Published private(set) var runtimeArtifactID: ApkArtifact.ID?
  @Published private(set) var runtimeView: RuntimeViewNode?
  @Published private(set) var runtimeActivityInfo: RuntimeActivityInfo?

  let supportedContentTypes: [UTType] = [
    UTType(filenameExtension: "apk") ?? .data,
  ]

  private let importer: ApkImporter
  private let runtimeSession: RustRuntimeSession
  private let artifactStore: ApkArtifactStore

  init(
    importer: ApkImporter? = nil,
    runtimeSession: RustRuntimeSession? = nil,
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
    self.runtimeSession = runtimeSession ?? RustRuntimeSession()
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
    guard isImporting == false else {
      return
    }

    do {
      let urls = try result.get()
      guard urls.isEmpty == false else {
        notice = "没有选择 APK 文件"
        return
      }
      startImport(urls)
    } catch {
      if (error as? CocoaError)?.code == .userCancelled {
        return
      }
      notice = error.localizedDescription
    }
  }

  func launch(_ artifact: ApkArtifact) {
    if isRuntimeRunning(for: artifact) {
      runtimeSession.stop()
      runtimeArtifactID = nil
      runtimeView = nil
      runtimeActivityInfo = nil
      notice = "已停止 \(artifact.displayName) 的运行时进程"
      return
    }

    if runtimeSession.isRunning {
      runtimeSession.stop()
      runtimeArtifactID = nil
      runtimeView = nil
      runtimeActivityInfo = nil
    }

    do {
      let sessionInfo = try runtimeSession.start(apkURL: URL(fileURLWithPath: artifact.sourcePath))
      runtimeArtifactID = artifact.id
      runtimeView = sessionInfo.rootView
      runtimeActivityInfo = sessionInfo.activity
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
      runtimeArtifactID = nil
      runtimeView = .diagnostic(
        title: "Activity 暂不可运行",
        detail: error.localizedDescription
      )
      runtimeActivityInfo = nil
      notice = error.localizedDescription
    }
  }

  func isRuntimeRunning(for artifact: ApkArtifact) -> Bool {
    runtimeArtifactID == artifact.id && runtimeSession.isRunning
  }

  func openArtifact(_ artifact: ApkArtifact) {
    selectedArtifactID = artifact.id
    if isRuntimeRunning(for: artifact) == false {
      launch(artifact)
    }
  }

  func removeArtifact(_ artifact: ApkArtifact) {
    if isRuntimeRunning(for: artifact) {
      runtimeSession.stop()
      runtimeArtifactID = nil
      runtimeView = nil
      runtimeActivityInfo = nil
    }
    artifacts.removeAll { $0.id == artifact.id }
    try? FileManager.default.removeItem(atPath: artifact.sourcePath)
    selectedArtifactID = artifacts.first?.id
    do {
      try artifactStore.save(artifacts)
      notice = "已移除 (artifact.displayName)"
    } catch {
      notice = "已移除 (artifact.displayName)，安装记录暂未保存"
    }
  }

  private func startImport(_ urls: [URL]) {
    isImporting = true
    notice = "正在解析 \(urls.count) 个 APK 文件…"
    let importer = self.importer
    Task {
      let outcome = await Task.detached(priority: .userInitiated) {
        Self.importPackages(urls, using: importer)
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
    if outcome.artifacts.isEmpty == false {
      artifacts = mergeResult.artifacts
      selectedArtifactID = outcome.artifacts.first?.id
    }
    do {
      try artifactStore.save(artifacts)
      notice = outcome.notice
    } catch {
      notice = "(outcome.notice)，安装记录暂未保存"
    }
  }

  private struct ImportOutcome: Sendable {
    let artifacts: [ApkArtifact]
    let failures: [String]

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
    using importer: ApkImporter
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
    return ImportOutcome(artifacts: artifacts, failures: failures)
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
