import Foundation

@MainActor
public final class RuntimeSessionCoordinator {
  private let locator: RuntimeExecutableLocator
  private var sessions: [UUID: RustRuntimeSession] = [:]
  private var infos: [UUID: RustRuntimeSessionInfo] = [:]

  public init(locator: RuntimeExecutableLocator = RuntimeExecutableLocator()) {
    self.locator = locator
  }

  public func start(for artifact: ApkArtifact) throws -> RustRuntimeSessionInfo {
    stop(for: artifact.id)
    let session = RustRuntimeSession(locator: locator)
    do {
      let info = try session.start(apkURL: URL(fileURLWithPath: artifact.sourcePath))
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
}
