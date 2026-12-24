import DroidNestCore
import Foundation
import UniformTypeIdentifiers

@MainActor
final class AppModel: ObservableObject {
  @Published private(set) var artifacts: [ApkArtifact] = []
  @Published var notice: String?

  let supportedContentTypes: [UTType] = [
    UTType(filenameExtension: "apk") ?? .data,
    UTType(filenameExtension: "apks") ?? .data,
    UTType(filenameExtension: "apkm") ?? .data,
    UTType(filenameExtension: "xapk") ?? .data,
  ]

  func importPackages(from result: Result<[URL], Error>) {
    do {
      let urls = try result.get()
      let imported = try urls.map(importPackage)
      artifacts.append(contentsOf: imported)
      notice = imported.isEmpty ? "没有导入新的 APK 文件" : "已导入 \(imported.count) 个 APK 文件"
    } catch {
      notice = error.localizedDescription
    }
  }

  func launch(_ artifact: ApkArtifact) {
    notice = "\(artifact.displayName) 已加入启动列表，Android runtime 仍在开发中"
  }

  private func importPackage(from url: URL) throws -> ApkArtifact {
    let artifact = try inspectApk(at: url)
    let importsDirectory = try makeImportsDirectory()
    let destination = importsDirectory.appendingPathComponent(
      "\(artifact.id.uuidString)-\(artifact.fileName)")

    guard FileManager.default.fileExists(atPath: destination.path) == false else {
      return try inspectApk(at: destination)
    }

    let hasSecurityScope = url.startAccessingSecurityScopedResource()
    defer {
      if hasSecurityScope {
        url.stopAccessingSecurityScopedResource()
      }
    }

    try FileManager.default.copyItem(at: url, to: destination)
    return try inspectApk(at: destination)
  }

  private func makeImportsDirectory() throws -> URL {
    let applicationSupport = try FileManager.default.url(
      for: .applicationSupportDirectory,
      in: .userDomainMask,
      appropriateFor: nil,
      create: true
    )
    let directory = applicationSupport.appendingPathComponent(
      "DroidNest/Imports", isDirectory: true)
    try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    return directory
  }
}
