import Foundation

public enum ApkArtifactStoreError: LocalizedError, Equatable, Sendable {
  case invalidCatalog

  public var errorDescription: String? {
    switch self {
    case .invalidCatalog:
      return "DroidNest 的应用记录已损坏，请重新导入 APK 文件。"
    }
  }
}

public struct ApkArtifactStore: Sendable {
  private let fileURL: URL

  public init(fileURL: URL) {
    self.fileURL = fileURL
  }

  public struct MergeResult: Equatable, Sendable {
    public let artifacts: [ApkArtifact]
    public let obsoleteSourcePaths: [String]

    public init(artifacts: [ApkArtifact], obsoleteSourcePaths: [String]) {
      self.artifacts = artifacts
      self.obsoleteSourcePaths = obsoleteSourcePaths
    }
  }

  public func merge(
    _ importedArtifacts: [ApkArtifact],
    into existingArtifacts: [ApkArtifact]
  ) -> MergeResult {
    var mergedArtifacts = existingArtifacts
    var obsoleteSourcePaths: [String] = []

    for importedArtifact in importedArtifacts {
      guard let existingIndex = mergedArtifacts.firstIndex(where: {
        $0.packageInfo.packageName == importedArtifact.packageInfo.packageName
      }) else {
        mergedArtifacts.append(importedArtifact)
        continue
      }

      let existingArtifact = mergedArtifacts[existingIndex]
      if existingArtifact.sourceDigest != nil,
        existingArtifact.sourceDigest == importedArtifact.sourceDigest
      {
        obsoleteSourcePaths.append(importedArtifact.sourcePath)
      } else {
        obsoleteSourcePaths.append(existingArtifact.sourcePath)
        mergedArtifacts[existingIndex] = importedArtifact
      }
    }

    return MergeResult(
      artifacts: mergedArtifacts,
      obsoleteSourcePaths: obsoleteSourcePaths
    )
  }

  public func load() throws -> [ApkArtifact] {
    guard FileManager.default.fileExists(atPath: fileURL.path) else {
      return []
    }

    do {
      let data = try Data(contentsOf: fileURL)
      return try JSONDecoder().decode([ApkArtifact].self, from: data)
    } catch let error as ApkArtifactStoreError {
      throw error
    } catch {
      throw ApkArtifactStoreError.invalidCatalog
    }
  }

  public func save(_ artifacts: [ApkArtifact]) throws {
    let directory = fileURL.deletingLastPathComponent()
    try FileManager.default.createDirectory(
      at: directory,
      withIntermediateDirectories: true
    )
    let encoder = JSONEncoder()
    encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
    let data = try encoder.encode(artifacts)
    try data.write(to: fileURL, options: .atomic)
  }
}
