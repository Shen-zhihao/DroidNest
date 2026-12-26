import Foundation

@MainActor
public final class RuntimeSessionCoordinator {
  private let locator: RuntimeExecutableLocator
  private let storageRootURL: URL
  private var sessions: [UUID: RustRuntimeSession] = [:]
  private var infos: [UUID: RustRuntimeSessionInfo] = [:]

  public init(
    locator: RuntimeExecutableLocator = RuntimeExecutableLocator(),
    storageRootURL: URL? = nil
  ) {
    self.locator = locator
    self.storageRootURL = storageRootURL ?? Self.defaultStorageRootURL()
  }

  public func start(for artifact: ApkArtifact) throws -> RustRuntimeSessionInfo {
    stop(for: artifact.id)
    let session = RustRuntimeSession(locator: locator)
    let appStorageURL = storageRootURL.appendingPathComponent(
      Self.storageDirectoryName(for: artifact),
      isDirectory: true
    )
    do {
      let info = try session.start(
        apkURL: URL(fileURLWithPath: artifact.sourcePath),
        storageRootURL: appStorageURL
      )
      sessions[artifact.id] = session
      infos[artifact.id] = info
      return info
    } catch {
      session.stop()
      throw error
    }
  }

  public func stop(for artifactID: ApkArtifact.ID) {
    sessions.removeValue(forKey: artifactID)?.stop()
    infos.removeValue(forKey: artifactID)
  }

  public func stopAll() {
    for session in sessions.values {
      session.stop()
    }
    sessions.removeAll()
    infos.removeAll()
  }

  public func isRunning(for artifactID: ApkArtifact.ID) -> Bool {
    sessions[artifactID]?.isRunning == true
  }

  public func info(for artifactID: ApkArtifact.ID) -> RustRuntimeSessionInfo? {
    infos[artifactID]
  }

  public func sendInput(_ input: RuntimeInputEvent, to artifactID: ApkArtifact.ID) throws {
    guard let session = sessions[artifactID], session.isRunning else {
      throw RustRuntimeSessionError.runtimeFailed
    }
    try session.sendInput(input)
  }

  public func writeClipboard(_ text: String, to artifactID: ApkArtifact.ID) throws {
    guard let session = sessions[artifactID], session.isRunning else {
      throw RustRuntimeSessionError.runtimeFailed
    }
    try session.writeClipboard(text)
  }

  public func readClipboard(from artifactID: ApkArtifact.ID) throws -> String? {
    guard let session = sessions[artifactID], session.isRunning else {
      throw RustRuntimeSessionError.runtimeFailed
    }
    return try session.readClipboard()
  }

  public func writeStorage(_ text: String, at path: String, to artifactID: ApkArtifact.ID) throws {
    guard let session = sessions[artifactID], session.isRunning else {
      throw RustRuntimeSessionError.runtimeFailed
    }
    try session.writeStorage(text, at: path)
  }

  public func readStorage(at path: String, from artifactID: ApkArtifact.ID) throws -> String? {
    guard let session = sessions[artifactID], session.isRunning else {
      throw RustRuntimeSessionError.runtimeFailed
    }
    return try session.readStorage(at: path)
  }

  public func deleteStorage(at path: String, from artifactID: ApkArtifact.ID) throws {
    guard let session = sessions[artifactID], session.isRunning else {
      throw RustRuntimeSessionError.runtimeFailed
    }
    try session.deleteStorage(at: path)
  }

  private static func defaultStorageRootURL() -> URL {
    let applicationSupport = FileManager.default.urls(
      for: .applicationSupportDirectory,
      in: .userDomainMask
    ).first
      ?? FileManager.default.homeDirectoryForCurrentUser
        .appendingPathComponent("Library/Application Support", isDirectory: true)
    return applicationSupport.appendingPathComponent("DroidNest/AppData", isDirectory: true)
  }

  private static func storageDirectoryName(for artifact: ApkArtifact) -> String {
    let packageName = artifact.packageInfo.packageName
    let allowed = CharacterSet.alphanumerics.union(CharacterSet(charactersIn: "._-"))
    guard packageName.isEmpty == false,
      packageName != ".",
      packageName != "..",
      packageName.unicodeScalars.allSatisfy({ allowed.contains($0) })
    else {
      return artifact.id.uuidString
    }
    return packageName
  }
}
