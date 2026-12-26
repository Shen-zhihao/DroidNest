import Foundation

public protocol ApkPackageInspecting: Sendable {
  func inspectApk(at url: URL) throws -> ApkPackageInfo
}

public struct ApkImporter: Sendable {
  private let inspector: any ApkPackageInspecting
  private let importsDirectory: URL

  public init(inspector: any ApkPackageInspecting, importsDirectory: URL) {
    self.inspector = inspector
    self.importsDirectory = importsDirectory
  }

  public func importPackage(from url: URL) throws -> ApkArtifact {
    let hasSecurityScope = url.startAccessingSecurityScopedResource()
    defer {
      if hasSecurityScope {
        url.stopAccessingSecurityScopedResource()
      }
    }

    let fileInfo = try inspectApkFile(at: url)
    try FileManager.default.createDirectory(at: importsDirectory, withIntermediateDirectories: true)
    let identifier = UUID()
    let destination = importsDirectory.appendingPathComponent(
      "\(identifier.uuidString)-\(fileInfo.fileName)")
    try FileManager.default.copyItem(at: url, to: destination)

    do {
      let packageInfo = try inspector.inspectApk(at: destination)
      return ApkArtifact(
        id: identifier,
        sourcePath: destination.path,
        fileName: fileInfo.fileName,
        byteCount: fileInfo.byteCount,
        packageInfo: packageInfo,
        sourceDigest: fileInfo.sourceDigest
      )
    } catch {
      try? FileManager.default.removeItem(at: destination)
      throw error
    }
  }
}
