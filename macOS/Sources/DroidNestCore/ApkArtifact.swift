import Foundation

public enum ApkArtifactError: LocalizedError, Equatable {
  case unsupportedFileType
  case fileDoesNotExist
  case fileIsNotRegular

  public var errorDescription: String? {
    switch self {
    case .unsupportedFileType:
      return "DroidNest currently imports APK, APKS, APKM, and XAPK files."
    case .fileDoesNotExist:
      return "The selected package no longer exists."
    case .fileIsNotRegular:
      return "The selected package is not a regular file."
    }
  }
}

public struct ApkArtifact: Identifiable, Codable, Equatable, Sendable {
  public let id: UUID
  public let sourcePath: String
  public let fileName: String
  public let byteCount: Int64

  public init(id: UUID = UUID(), sourcePath: String, fileName: String, byteCount: Int64) {
    self.id = id
    self.sourcePath = sourcePath
    self.fileName = fileName
    self.byteCount = byteCount
  }

  public var displayName: String {
    URL(fileURLWithPath: fileName).deletingPathExtension().lastPathComponent
  }
}

public func inspectApk(at url: URL) throws -> ApkArtifact {
  guard FileManager.default.fileExists(atPath: url.path) else {
    throw ApkArtifactError.fileDoesNotExist
  }

  var isDirectory: ObjCBool = false
  guard FileManager.default.fileExists(atPath: url.path, isDirectory: &isDirectory),
    !isDirectory.boolValue
  else {
    throw ApkArtifactError.fileIsNotRegular
  }

  let allowedExtensions = Set(["apk", "apks", "apkm", "xapk"])
  guard allowedExtensions.contains(url.pathExtension.lowercased()) else {
    throw ApkArtifactError.unsupportedFileType
  }

  let attributes = try FileManager.default.attributesOfItem(atPath: url.path)
  let byteCount = (attributes[.size] as? NSNumber)?.int64Value ?? 0

  return ApkArtifact(
    sourcePath: url.path,
    fileName: url.lastPathComponent,
    byteCount: byteCount
  )
}
