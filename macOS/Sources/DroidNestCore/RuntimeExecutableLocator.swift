import Foundation

public struct RuntimeExecutableLocator: Sendable {
  public static let environmentKey = "DROIDNEST_RUNTIME_PATH"
  private static let runtimeExecutableName = "droidnest-runtime"
  private static let maximumAncestorDepth = 8

  public let environment: [String: String]
  public let executableURL: URL
  public let bundleURL: URL?
  public let currentDirectoryURL: URL

  public init(
    environment: [String: String] = ProcessInfo.processInfo.environment,
    executableURL: URL = Bundle.main.executableURL
      ?? URL(fileURLWithPath: CommandLine.arguments[0]),
    bundleURL: URL? = Bundle.main.bundleURL,
    currentDirectoryURL: URL = URL(fileURLWithPath: FileManager.default.currentDirectoryPath)
  ) {
    self.environment = environment
    self.executableURL = executableURL
    self.bundleURL = bundleURL
    self.currentDirectoryURL = currentDirectoryURL
  }

  public func locate() -> URL? {
    if let bundleURL, bundleURL.pathExtension == "app" {
      let helper = bundleURL.appendingPathComponent("Contents/Helpers")
        .appendingPathComponent(Self.runtimeExecutableName)
      guard isExecutableFile(helper),
        helper.resolvingSymlinksInPath().path
          == bundleURL.resolvingSymlinksInPath()
          .appendingPathComponent("Contents/Helpers").appendingPathComponent(
            Self.runtimeExecutableName
          ).path
      else { return nil }
      return helper
    }
    if let overridePath = environment[Self.environmentKey], overridePath.isEmpty == false {
      let overrideURL = URL(fileURLWithPath: overridePath)
      return isExecutableFile(overrideURL) ? overrideURL : nil
    }

    if let bundledRuntime = bundledRuntimeCandidates().first(where: { isExecutableFile($0) }) {
      return bundledRuntime
    }

    return repositoryRuntimeCandidate()
  }

  private func bundledRuntimeCandidates() -> [URL] {
    guard let bundleURL else {
      return []
    }
    let executableName = Self.runtimeExecutableName
    return [
      bundleURL.appendingPathComponent("Contents/Helpers")
        .appendingPathComponent(executableName),
      bundleURL.appendingPathComponent("Contents/Resources")
        .appendingPathComponent(executableName),
      bundleURL.appendingPathComponent(executableName),
    ]
  }

  private func repositoryRuntimeCandidate() -> URL? {
    let executableName = Self.runtimeExecutableName
    let searchRoots = [executableURL.deletingLastPathComponent(), currentDirectoryURL]
    var candidates: [URL] = []

    for root in searchRoots {
      var directory = root
      for _ in 0..<Self.maximumAncestorDepth {
        for profile in ["release", "debug"] {
          let candidate =
            directory
            .appendingPathComponent("runtime")
            .appendingPathComponent("target")
            .appendingPathComponent(profile)
            .appendingPathComponent(executableName)
          if isExecutableFile(candidate) {
            candidates.append(candidate)
          }
        }
        let parent = directory.deletingLastPathComponent()
        if parent.path == directory.path {
          break
        }
        directory = parent
      }
    }

    var selected: (url: URL, modifiedAt: Date)?
    let fileManager = FileManager.default
    for candidate in candidates {
      let attributes = try? fileManager.attributesOfItem(atPath: candidate.path)
      let modifiedAt = (attributes?[.modificationDate] as? Date) ?? .distantPast
      if let current = selected {
        if modifiedAt > current.modifiedAt {
          selected = (candidate, modifiedAt)
        }
      } else {
        selected = (candidate, modifiedAt)
      }
    }
    return selected?.url
  }

  private func isExecutableFile(_ url: URL) -> Bool {
    var isDirectory: ObjCBool = false
    guard FileManager.default.fileExists(atPath: url.path, isDirectory: &isDirectory),
      isDirectory.boolValue == false
    else {
      return false
    }
    return FileManager.default.isExecutableFile(atPath: url.path)
  }
}
