import Foundation

@MainActor
public final class RuntimeSessionCoordinator {
  private let locator: RuntimeExecutableLocator
  private let storageRootURL: URL
  private var sessions: [UUID: RustRuntimeSession] = [:]
  private var pending: [UUID: FileHandle] = [:]
  private var frameSessions: [UUID: FrameSession] = [:]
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

  nonisolated private static func prepare(
    _ session: sending RustRuntimeSession, input: FileHandle
  ) async throws -> sending (RustRuntimeSession, RustRuntimeSessionInfo) {
    let info = try await withTaskCancellationHandler {
      try session.completeStartup()
    } onCancel: {
      // EOF requests shutdown even while the caller is waiting for the first frame.
      try? input.close()
    }
    return (session, info)
  }

  public func startInBackground(for artifact: ApkArtifact, web: Bool) async throws
    -> RustRuntimeSessionInfo
  {
    try await startInBackground(for: artifact, networkMode: web ? .web : .offline)
  }

  public func startInBackground(
    for artifact: ApkArtifact, networkMode: RuntimeNetworkMode = .offline
  ) async throws -> RustRuntimeSessionInfo {
    try Task.checkCancellation()
    stop(for: artifact.id)
    let storage = storageRootURL.appendingPathComponent(
      Self.storageDirectoryName(for: artifact), isDirectory: true)
    // Foundation delivers task exit on the run loop that launched it.
    // Keep that ownership on MainActor, move the blocking handshake off it.
    let channel = RustRuntimeSession(locator: locator)
    try channel.startProcess(
      apkURL: URL(fileURLWithPath: artifact.sourcePath), storageRootURL: storage,
      networkMode: networkMode)
    guard let input = channel.pendingInput, let process = channel.process else {
      throw RustRuntimeSessionError.runtimeFailed
    }
    pending[artifact.id] = input
    defer {
      if pending[artifact.id] === input { pending.removeValue(forKey: artifact.id) }
    }
    let (session, info): (RustRuntimeSession, RustRuntimeSessionInfo)
    do {
      (session, info) = try await Self.prepare(channel, input: input)
    } catch {
      guard pending[artifact.id] === input, !Task.isCancelled else { throw CancellationError() }
      throw error
    }
    guard pending[artifact.id] === input, !Task.isCancelled else {
      session.stop()
      throw CancellationError()
    }
    if case .frame = info.rootView {
      frameSessions[artifact.id] = FrameSession(
        channel: session, process: process, networkMode: networkMode)
    } else {
      guard networkMode == .offline else {
        session.stop()
        throw RustRuntimeSessionError.invalidResponse
      }
      sessions[artifact.id] = session
    }
    infos[artifact.id] = info
    return info
  }

  public func stop(for artifactID: ApkArtifact.ID) {
    try? pending.removeValue(forKey: artifactID)?.close()
    frameSessions.removeValue(forKey: artifactID)?.finish()
    sessions.removeValue(forKey: artifactID)?.stop()
    infos.removeValue(forKey: artifactID)
  }

  public func stopAll() {
    for input in pending.values { try? input.close() }
    pending.removeAll()
    for session in frameSessions.values { session.finish() }
    frameSessions.removeAll()
    for session in sessions.values {
      session.stop()
    }
    sessions.removeAll()
    infos.removeAll()
  }

  public func isRunning(for artifactID: ApkArtifact.ID) -> Bool {
    sessions[artifactID]?.isRunning == true || frameSessions[artifactID]?.process.isRunning == true
  }

  public func info(for artifactID: ApkArtifact.ID) -> RustRuntimeSessionInfo? {
    infos[artifactID]
  }

  public func frameAccess(for artifactID: ApkArtifact.ID) -> FrameSessionAccess? {
    guard let session = frameSessions[artifactID], session.process.isRunning else { return nil }
    return session.access
  }

  @discardableResult
  public func sendInput(_ input: RuntimeInputEvent, to artifactID: ApkArtifact.ID) throws
    -> RuntimeViewNode?
  {
    guard let session = sessions[artifactID], session.isRunning else {
      throw RustRuntimeSessionError.runtimeFailed
    }
    defer {
      if !session.isRunning { stop(for: artifactID) }
    }
    guard let updated = try session.sendInput(input) else { return nil }
    infos[artifactID]?.rootView = updated
    return updated
  }

  public func enqueueFrameInput(
    _ input: RuntimeInputEvent, to id: UUID, from source: FrameSessionAccess? = nil,
    completion: @escaping @MainActor @Sendable (Result<RuntimeViewNode?, Error>) -> Void
  ) {
    guard let session = frameSessions[id] else {
      completion(.failure(RustRuntimeSessionError.runtimeFailed))
      return
    }
    if let source, source != session.access {
      completion(.success(nil))
      return
    }
    guard session.process.isRunning else {
      stop(for: id)
      completion(.failure(RustRuntimeSessionError.runtimeFailed))
      return
    }
    if input.kind == "refresh", session.access.mode == .offline {
      completion(.success(nil))
      return
    }
    session.enqueue(input) { [weak self, weak session] result in
      guard let self, let session, self.frameSessions[id] === session else { return }
      switch result {
      case .failure:
        self.stop(for: id)
      case .success(let view):
        if let view { self.infos[id]?.rootView = view }
      }
      completion(result)
    }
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
    let applicationSupport =
      FileManager.default.urls(
        for: .applicationSupportDirectory,
        in: .userDomainMask
      ).first
      ?? FileManager.default.homeDirectoryForCurrentUser
      .appendingPathComponent("Library/Application Support", isDirectory: true)
    return applicationSupport.appendingPathComponent("DroidNest/AppData", isDirectory: true)
  }

  private static func storageDirectoryName(for artifact: ApkArtifact) -> String {
    artifact.id.uuidString
  }
}
