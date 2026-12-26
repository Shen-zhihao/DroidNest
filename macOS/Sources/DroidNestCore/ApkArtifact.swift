import Foundation
import CryptoKit

public enum ApkArtifactError: LocalizedError, Equatable, Sendable {
  case unsupportedFileType
  case fileDoesNotExist
  case fileIsNotRegular

  public var errorDescription: String? {
    switch self {
    case .unsupportedFileType:
      return "目前只能导入 APK 文件。"
    case .fileDoesNotExist:
      return "所选安装包已不存在，可能已被移动或删除。"
    case .fileIsNotRegular:
      return "所选路径不是有效的 APK 文件。"
    }
  }
}

public struct ApkPackageInfo: Codable, Equatable, Sendable {
  public let packageName: String
  public let versionCode: Int64?
  public let versionName: String?
  public let abis: [String]
  public let permissions: [String]

  public init(
    packageName: String,
    versionCode: Int64?,
    versionName: String?,
    abis: [String],
    permissions: [String]
  ) {
    self.packageName = packageName
    self.versionCode = versionCode
    self.versionName = versionName
    self.abis = abis
    self.permissions = permissions
  }
}

public struct ApkFileInfo: Equatable, Sendable {
  public let fileName: String
  public let byteCount: Int64
  public let sourceDigest: String?

  public init(fileName: String, byteCount: Int64, sourceDigest: String? = nil) {
    self.fileName = fileName
    self.byteCount = byteCount
    self.sourceDigest = sourceDigest
  }
}

public struct ApkArtifact: Identifiable, Codable, Equatable, Sendable {
  public let id: UUID
  public let sourcePath: String
  public let fileName: String
  public let byteCount: Int64
  public let packageInfo: ApkPackageInfo
  public let sourceDigest: String?

  public init(
    id: UUID = UUID(),
    sourcePath: String,
    fileName: String,
    byteCount: Int64,
    packageInfo: ApkPackageInfo,
    sourceDigest: String? = nil
  ) {
    self.id = id
    self.sourcePath = sourcePath
    self.fileName = fileName
    self.byteCount = byteCount
    self.packageInfo = packageInfo
    self.sourceDigest = sourceDigest
  }

  public var displayName: String {
    URL(fileURLWithPath: fileName).deletingPathExtension().lastPathComponent
  }
}

public func inspectApkFile(at url: URL) throws -> ApkFileInfo {
  guard FileManager.default.fileExists(atPath: url.path) else {
    throw ApkArtifactError.fileDoesNotExist
  }

  var isDirectory: ObjCBool = false
  guard FileManager.default.fileExists(atPath: url.path, isDirectory: &isDirectory),
    !isDirectory.boolValue
  else {
    throw ApkArtifactError.fileIsNotRegular
  }

  guard url.pathExtension.lowercased() == "apk" else {
    throw ApkArtifactError.unsupportedFileType
  }

  let attributes = try FileManager.default.attributesOfItem(atPath: url.path)
  let byteCount = (attributes[.size] as? NSNumber)?.int64Value ?? 0
  let sourceDigest = try sha256Digest(at: url)

  return ApkFileInfo(
    fileName: url.lastPathComponent,
    byteCount: byteCount,
    sourceDigest: sourceDigest
  )
}

private func sha256Digest(at url: URL) throws -> String {
  let handle = try FileHandle(forReadingFrom: url)
  defer {
    try? handle.close()
  }

  var hasher = SHA256()
  while let data = try handle.read(upToCount: 1024 * 1024), data.isEmpty == false {
    hasher.update(data: data)
  }
  return hasher.finalize().map { String(format: "%02x", $0) }.joined()
}
