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
