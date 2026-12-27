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
    // Resolve the last version of each package before comparing it with a
    // running installation. Preserve the order in which packages appeared.
    var latest = Dictionary(
      importedArtifacts.map { ($0.packageInfo.packageName, $0) },
      uniquingKeysWith: { _, last in last }
    )
    for input in importedArtifacts {
      guard let importedArtifact = latest.removeValue(forKey: input.packageInfo.packageName) else {
        continue
      }
      guard
        let existingIndex = mergedArtifacts.firstIndex(where: {
          $0.packageInfo.packageName == importedArtifact.packageInfo.packageName
        })
      else {
        mergedArtifacts.append(importedArtifact)
        continue
      }

      let existingArtifact = mergedArtifacts[existingIndex]
      if existingArtifact.sourceDigest != nil,
        existingArtifact.sourceDigest == importedArtifact.sourceDigest
      {
        continue
      }
      mergedArtifacts[existingIndex] = importedArtifact
    }

    let retained = Set(mergedArtifacts.map(\.sourcePath))
    let obsoleteSourcePaths = (existingArtifacts + importedArtifacts)
      .map(\.sourcePath).filter { !retained.contains($0) }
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
