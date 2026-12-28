import Darwin
import Foundation
import ImageIO

public enum RustRuntimeSessionError: LocalizedError, Equatable, Sendable {
  case runtimeUnavailable
  case runtimeFailed
  case invalidResponse
  case rejected(code: String)

  public var errorDescription: String? {
    switch self {
    case .runtimeUnavailable:
      return "运行时组件不可用，请重新构建应用。"
    case .runtimeFailed:
      return "运行时进程启动失败。"
    case .invalidResponse:
      return "运行时启动响应无效。"
    case .rejected(let code):
      switch code {
      case "package_not_found":
        return "找不到所选安装包，它可能已被移动或删除。"
      case "not_regular_file":
        return "所选路径不是有效的 APK 文件。"
      case "manifest_missing":
        return "安装包中缺少 AndroidManifest.xml。"
      case "manifest_invalid":
        return "AndroidManifest.xml 无法解析，安装包可能已损坏。"
      case "package_name_missing":
        return "AndroidManifest.xml 中没有声明包名。"
      case "launch_activity_missing":
        return "安装包中没有可启动的 Activity。"
      case "dex_missing":
        return "安装包中缺少 classes.dex。"
      case "dex_too_large":
        return "classes.dex 过大，无法加载。"
      case "dex_unreadable":
        return "无法读取安装包中的 classes.dex。"
      case "dex_invalid":
        return "classes.dex 格式无效，无法加载。"
      case "activity_class_missing":
        return "启动 Activity 不在 classes.dex 中。"
      case "application_class_missing":
        return "安装包的应用入口不在当前可加载的代码中。"
      case "application_startup_failed":
        return "应用初始化失败，暂时无法打开。"
      case "engine_startup_failed":
        return "应用未能启动，请检查本机运行组件。"
      case "engine_input_failed":
        return "应用已停止响应，请重新打开。"
      case "invalid_jni_call":
        return "应用传入的原生方法参数或字符串范围无效。"
      case "native_library_unsupported":
        return "此应用依赖当前版本无法运行的 Android 原生库。"
      case "execution_limit":
        return "应用启动超过了当前运行时的执行限制。"
      case "activity_not_running":
        return "Activity 当前没有运行。"
      case "unsupported_opcode", "unsupported_method", "invalid_view_argument", "view_missing":
        return "当前 APK 使用了尚未支持的界面指令。"
      case "invalid_clipboard_operation", "invalid_clipboard_request":
        return "当前 APK 发起了无效的剪贴板请求。"
      case "invalid_storage_request", "storage_path_traversal":
        return "当前 APK 发起了无效的应用存储请求。"
      case "storage_unavailable", "storage_io_error":
        return "应用存储暂时不可用。"
      default:
        return "无法启动该安装包。"
      }
    }
  }
}

public enum RuntimeActivityState: String, Codable, Equatable, Sendable {
  case loaded
  case created
  case started
  case resumed
  case paused
  case stopped
  case destroyed
}

public struct RuntimeActivityInfo: Codable, Equatable, Sendable {
  public let className: String
  public let dexVersion: String
  public let declaredMethodCount: UInt32
  public let onCreateCodeUnits: UInt32?

  public init(
    className: String,
    dexVersion: String,
    declaredMethodCount: UInt32,
    onCreateCodeUnits: UInt32?
  ) {
    self.className = className
    self.dexVersion = dexVersion
    self.declaredMethodCount = declaredMethodCount
    self.onCreateCodeUnits = onCreateCodeUnits
  }
}

public enum RuntimeLayoutDimension: Codable, Equatable, Sendable {
  case wrapContent
  case matchParent
  case dp(UInt32)

  private enum CodingKeys: String, CodingKey {
    case kind
    case value
  }

  public init(from decoder: Decoder) throws {
    let container = try decoder.container(keyedBy: CodingKeys.self)
    switch try container.decode(String.self, forKey: .kind) {
    case "wrapContent":
      self = .wrapContent
    case "matchParent":
      self = .matchParent
    case "dp":
      self = .dp(try container.decode(UInt32.self, forKey: .value))
    default:
      throw DecodingError.dataCorruptedError(
        forKey: .kind,
        in: container,
        debugDescription: "unsupported layout dimension"
      )
    }
  }

  public func encode(to encoder: Encoder) throws {
    var container = encoder.container(keyedBy: CodingKeys.self)
    switch self {
    case .wrapContent:
      try container.encode("wrapContent", forKey: .kind)
    case .matchParent:
      try container.encode("matchParent", forKey: .kind)
    case .dp(let value):
      try container.encode("dp", forKey: .kind)
      try container.encode(value, forKey: .value)
    }
  }
}

public indirect enum RuntimeViewNode: Codable, Equatable, Sendable {
  case empty
  case frame(sequence: UInt32, width: Int, height: Int, png: Data)
  case text(String)
  case diagnostic(title: String, detail: String, firstUnsupportedOperation: String?)
  case button(String, targetID: UInt32? = nil)
  case image(String)
  case column(children: [RuntimeViewNode], spacing: UInt32, padding: UInt32)
  case row(children: [RuntimeViewNode], spacing: UInt32, padding: UInt32)
  case scroll(child: RuntimeViewNode, padding: UInt32)
  case spacer(width: UInt32, height: UInt32)
  case layout(
    child: RuntimeViewNode,
    width: RuntimeLayoutDimension,
    height: RuntimeLayoutDimension,
    padding: UInt32
  )

  private enum CodingKeys: String, CodingKey {
    case type
    case sequence, png
    case text
    case targetID = "targetId"
    case title
    case detail
    case firstUnsupportedOperation
    case systemName
    case legacySystemName = "system_name"
    case children
    case spacing
    case padding
    case child
    case width
    case height
    case params
  }

  private enum LayoutParamsCodingKeys: String, CodingKey {
    case width
    case height
    case padding
  }

  public init(from decoder: Decoder) throws {
    let container = try decoder.container(keyedBy: CodingKeys.self)
    switch try container.decode(String.self, forKey: .type) {
    case "empty":
      self = .empty
    case "frame":
      let sequence = try container.decode(UInt32.self, forKey: .sequence)
      let width = try container.decode(Int.self, forKey: .width)
      let height = try container.decode(Int.self, forKey: .height)
      let png = try container.decode(Data.self, forKey: .png)
      guard sequence > 0, width == 400, height == 760, png.count <= 655_360,
        let source = CGImageSourceCreateWithData(png as CFData, nil),
        CGImageSourceGetType(source) as String? == "public.png",
        CGImageSourceGetCount(source) == 1,
        let metadata = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
        metadata[kCGImagePropertyPixelWidth] as? Int == width,
        metadata[kCGImagePropertyPixelHeight] as? Int == height,
        CGImageSourceCreateImageAtIndex(source, 0, nil) != nil
      else { throw RustRuntimeSessionError.invalidResponse }
      self = .frame(sequence: sequence, width: width, height: height, png: png)
    case "text":
      self = .text(try container.decode(String.self, forKey: .text))
    case "diagnostic":
      self = .diagnostic(
        title: try container.decode(String.self, forKey: .title),
        detail: try container.decode(String.self, forKey: .detail),
        firstUnsupportedOperation: try container.decodeIfPresent(
          String.self,
          forKey: .firstUnsupportedOperation
        )
      )
    case "button":
      self = .button(
        try container.decode(String.self, forKey: .text),
        targetID: try container.decodeIfPresent(UInt32.self, forKey: .targetID))
    case "image":
      self = .image(
        try container.decodeIfPresent(String.self, forKey: .systemName)
          ?? container.decode(String.self, forKey: .legacySystemName))
    case "column":
      self = .column(
        children: try container.decode([RuntimeViewNode].self, forKey: .children),
        spacing: try container.decodeIfPresent(UInt32.self, forKey: .spacing) ?? 0,
        padding: try container.decodeIfPresent(UInt32.self, forKey: .padding) ?? 0
      )
    case "row":
      self = .row(
        children: try container.decode([RuntimeViewNode].self, forKey: .children),
        spacing: try container.decodeIfPresent(UInt32.self, forKey: .spacing) ?? 0,
        padding: try container.decodeIfPresent(UInt32.self, forKey: .padding) ?? 0
      )
    case "scroll":
      self = .scroll(
        child: try container.decode(RuntimeViewNode.self, forKey: .child),
        padding: try container.decodeIfPresent(UInt32.self, forKey: .padding) ?? 0
      )
    case "spacer":
      self = .spacer(
        width: try container.decodeIfPresent(UInt32.self, forKey: .width) ?? 0,
        height: try container.decodeIfPresent(UInt32.self, forKey: .height) ?? 0
      )
    case "layout":
      let params = try container.nestedContainer(
        keyedBy: LayoutParamsCodingKeys.self, forKey: .params)
      self = .layout(
        child: try container.decode(RuntimeViewNode.self, forKey: .child),
        width: try params.decode(RuntimeLayoutDimension.self, forKey: .width),
        height: try params.decode(RuntimeLayoutDimension.self, forKey: .height),
        padding: try params.decodeIfPresent(UInt32.self, forKey: .padding) ?? 0
      )
    default:
      throw DecodingError.dataCorruptedError(
        forKey: .type,
        in: container,
        debugDescription: "unsupported runtime View type"
      )
    }
  }

  public func encode(to encoder: Encoder) throws {
    var container = encoder.container(keyedBy: CodingKeys.self)
    switch self {
    case .empty:
      try container.encode("empty", forKey: .type)
    case .frame(let sequence, let width, let height, let png):
      try container.encode("frame", forKey: .type)
      try container.encode(sequence, forKey: .sequence)
      try container.encode(width, forKey: .width)
      try container.encode(height, forKey: .height)
      try container.encode(png, forKey: .png)
    case .text(let text):
      try container.encode("text", forKey: .type)
      try container.encode(text, forKey: .text)
    case .diagnostic(let title, let detail, let firstUnsupportedOperation):
      try container.encode("diagnostic", forKey: .type)
      try container.encode(title, forKey: .title)
      try container.encode(detail, forKey: .detail)
      try container.encodeIfPresent(
        firstUnsupportedOperation,
        forKey: .firstUnsupportedOperation
      )
    case .button(let text, let targetID):
      try container.encode("button", forKey: .type)
      try container.encode(text, forKey: .text)
      try container.encodeIfPresent(targetID, forKey: .targetID)
    case .image(let systemName):
      try container.encode("image", forKey: .type)
      try container.encode(systemName, forKey: .systemName)
    case .column(let children, let spacing, let padding):
      try container.encode("column", forKey: .type)
      try container.encode(children, forKey: .children)
      try container.encode(spacing, forKey: .spacing)
      try container.encode(padding, forKey: .padding)
    case .row(let children, let spacing, let padding):
      try container.encode("row", forKey: .type)
      try container.encode(children, forKey: .children)
      try container.encode(spacing, forKey: .spacing)
      try container.encode(padding, forKey: .padding)
    case .scroll(let child, let padding):
      try container.encode("scroll", forKey: .type)
      try container.encode(child, forKey: .child)
      try container.encode(padding, forKey: .padding)
    case .spacer(let width, let height):
      try container.encode("spacer", forKey: .type)
      try container.encode(width, forKey: .width)
      try container.encode(height, forKey: .height)
    case .layout(let child, let width, let height, let padding):
      try container.encode("layout", forKey: .type)
      try container.encode(child, forKey: .child)
      var params = container.nestedContainer(keyedBy: LayoutParamsCodingKeys.self, forKey: .params)
      try params.encode(width, forKey: .width)
      try params.encode(height, forKey: .height)
      try params.encode(padding, forKey: .padding)
    }
  }
}

public struct RustRuntimeSessionInfo: Codable, Equatable, Sendable {
  public let packageInfo: ApkPackageInfo
  public let activity: RuntimeActivityInfo
  public internal(set) var rootView: RuntimeViewNode
  public let launchActivityClassName: String
  public let activeActivityClassName: String

  public init(
    packageInfo: ApkPackageInfo,
    activity: RuntimeActivityInfo,
    rootView: RuntimeViewNode,
    launchActivityClassName: String? = nil,
    activeActivityClassName: String? = nil
  ) {
    self.packageInfo = packageInfo
    self.activity = activity
    self.rootView = rootView
    self.launchActivityClassName = launchActivityClassName ?? activity.className
    self.activeActivityClassName = activeActivityClassName ?? activity.className
  }
}

public struct RuntimeInputEvent: Codable, Equatable, Sendable {
  public let kind: String
  public let targetID: UInt32?
  public let x: Int?
  public let y: Int?
  public let key: String?
  public let modifiers: [String]

  private enum CodingKeys: String, CodingKey {
    case kind, x, y, key, modifiers
    case targetID = "targetId"
  }

  public init(
    kind: String,
    targetID: UInt32? = nil,
    x: Int? = nil,
    y: Int? = nil,
    key: String? = nil,
    modifiers: [String] = []
  ) {
    self.kind = kind
    self.targetID = targetID
    self.x = x
    self.y = y
    self.key = key
    self.modifiers = modifiers
  }
}

public enum RuntimeNetworkMode: CaseIterable, Sendable {
  case offline, web, relay
}

// A session has one owner. The coordinator transfers a freshly started
// channel to the main actor only after the initial handshake completes.
public final class RustRuntimeSession {
  public typealias RuntimeResolver = @Sendable () -> URL?

  private let resolveRuntime: RuntimeResolver
  private(set) var process: Process?
  var pendingInput: FileHandle? { inputPipe?.fileHandleForWriting }
  private var inputPipe: Pipe?
  private var outputPipe: Pipe?
  private var outputBuffer = Data()

  public private(set) var activityState: RuntimeActivityState?
  public private(set) var activityView: RuntimeViewNode?

  public init(runtimeURL: URL) {
    self.resolveRuntime = { runtimeURL }
  }

  public init(locator: RuntimeExecutableLocator = RuntimeExecutableLocator()) {
    self.resolveRuntime = { locator.locate() }
  }

  public var isRunning: Bool {
    process?.isRunning == true
  }

  public func start(apkURL: URL, storageRootURL: URL? = nil) throws -> RustRuntimeSessionInfo {
    try startProcess(apkURL: apkURL, storageRootURL: storageRootURL)
    return try completeStartup()
  }

  func startProcess(apkURL: URL, storageRootURL: URL?, networkMode: RuntimeNetworkMode = .offline)
    throws
  {
    stop()

    guard let runtimeURL = resolveRuntime() else {
      throw RustRuntimeSessionError.runtimeUnavailable
    }

    let inputPipe = Pipe()
    let outputPipe = Pipe()
    let process = Process()
    process.executableURL = runtimeURL
    var arguments = ["session", apkURL.path]
    if let storageRootURL {
      arguments.append(contentsOf: ["--storage-root", storageRootURL.path])
    }
    switch networkMode {
    case .offline: break
    case .web: arguments.append("--web-session")
    case .relay: arguments.append("--relay-session")
    }
    process.arguments = arguments
    process.standardInput = inputPipe
    process.standardOutput = outputPipe
    process.standardError = FileHandle.nullDevice

    do {
      try process.run()
    } catch {
      throw RustRuntimeSessionError.runtimeUnavailable
    }

    self.process = process
    self.inputPipe = inputPipe
    self.outputPipe = outputPipe
  }

  func completeStartup() throws -> RustRuntimeSessionInfo {
    guard let outputPipe else { throw RustRuntimeSessionError.runtimeFailed }
    do {
      let event = try readEvent(from: outputPipe.fileHandleForReading)
      guard event.event == "ready" else {
        if event.event == "error" {
          throw RustRuntimeSessionError.rejected(code: event.error?.code ?? "unknown")
        }
        throw RustRuntimeSessionError.invalidResponse
      }
      guard let sessionData = event.data,
        sessionData.package.packageName.isEmpty == false,
        sessionData.activity.className.isEmpty == false
      else {
        throw RustRuntimeSessionError.invalidResponse
      }
      activityState = .loaded
      activityView = nil
      try sendCommand("start_activity")
      let expectedStates = [
        RuntimeActivityState.created,
        RuntimeActivityState.started,
        RuntimeActivityState.resumed,
      ]
      var expectedStateIndex = 0
      let launchActivityClassName = sessionData.launchActivity ?? sessionData.activity.className
      var activeActivityClassName: String?
      while expectedStateIndex < expectedStates.count {
        let activityEvent = try readEvent(from: outputPipe.fileHandleForReading)
        if activityEvent.event == "view" {
          guard let view = activityEvent.view else {
            throw RustRuntimeSessionError.invalidResponse
          }
          if case .frame(let sequence, _, _, _) = view, sequence != 1 || !view.hasVisibleContent {
            throw RustRuntimeSessionError.invalidResponse
          }
          activityView = view
          continue
        }
        let expectedState = expectedStates[expectedStateIndex]
        guard activityEvent.event == "activity",
          let activity = activityEvent.activity,
          let state = RuntimeActivityState(rawValue: activity.state),
          state == expectedState
        else {
          if activityEvent.event == "error" {
            throw RustRuntimeSessionError.rejected(
              code: activityEvent.error?.launchCode ?? "unknown")
          }
          throw RustRuntimeSessionError.invalidResponse
        }
        if let activeActivityClassName {
          guard activeActivityClassName == activity.className else {
            throw RustRuntimeSessionError.invalidResponse
          }
        } else {
          activeActivityClassName = activity.className
        }
        activityState = state
        expectedStateIndex += 1
      }
      guard let rootView = activityView else {
        throw RustRuntimeSessionError.invalidResponse
      }
      let resolvedActiveActivityClassName =
        activeActivityClassName ?? sessionData.activity.className
      let activityInfo = RuntimeActivityInfo(
        className: resolvedActiveActivityClassName,
        dexVersion: sessionData.activity.dexVersion,
        declaredMethodCount: sessionData.activity.declaredMethodCount,
        onCreateCodeUnits: sessionData.activity.onCreateCodeUnits
      )
      return RustRuntimeSessionInfo(
        packageInfo: sessionData.package,
        activity: activityInfo,
        rootView: rootView,
        launchActivityClassName: launchActivityClassName,
        activeActivityClassName: resolvedActiveActivityClassName
      )
    } catch let error as RustRuntimeSessionError {
      terminateProcess()
      throw error
    } catch {
      terminateProcess()
      throw RustRuntimeSessionError.runtimeFailed
    }
  }

  public func stop() {
    guard let process else {
      activityState = nil
      clearResources()
      return
    }

    if process.isRunning {
      let shutdown = Data("{\"command\":\"shutdown\"}\n".utf8)
      try? inputPipe?.fileHandleForWriting.write(contentsOf: shutdown)
      try? inputPipe?.fileHandleForWriting.close()
      process.waitUntilExit()
    }
    activityState = nil
    clearResources()
  }

  @discardableResult
  public func sendInput(_ input: RuntimeInputEvent) throws -> RuntimeViewNode? {
    let requestID = UUID().uuidString
    let request = RuntimeInputRequest(
      command: "input",
      requestId: requestID,
      input: input
    )
    let data = try JSONEncoder().encode(request) + Data("\n".utf8)
    guard let inputPipe else {
      throw RustRuntimeSessionError.runtimeFailed
    }
    try inputPipe.fileHandleForWriting.write(contentsOf: data)
    guard let outputPipe else {
      throw RustRuntimeSessionError.runtimeFailed
    }
    let response = try readEvent(from: outputPipe.fileHandleForReading)
    let targeted = input.kind == "click" && input.targetID != nil
    if response.event == "error" {
      guard let error = response.error, response.ack == nil, response.view == nil,
        response.requestId == requestID || (!targeted && response.requestId == nil)
      else {
        throw RustRuntimeSessionError.invalidResponse
      }
      if targeted || error.code == "engine_input_failed" { stop() }
      throw RustRuntimeSessionError.rejected(code: error.code)
    }
    guard response.event == "ack",
      response.error == nil,
      response.requestId == requestID,
      response.ack?.kind == input.kind,
      let handled = response.ack?.handled
    else {
      throw RustRuntimeSessionError.invalidResponse
    }
    guard handled else {
      guard response.view == nil else { throw RustRuntimeSessionError.invalidResponse }
      return nil
    }
    if case .frame(let previous, _, _, _) = activityView {
      guard let updated = response.view, case .frame(let next, _, _, _) = updated,
        previous < UInt32.max, next == previous + 1,
        input.targetID == nil, ["tap", "keyDown", "refresh"].contains(input.kind)
      else {
        stop()
        throw RustRuntimeSessionError.invalidResponse
      }
      activityView = updated
      return updated
    }
    guard targeted, let updated = response.view else {
      throw RustRuntimeSessionError.invalidResponse
    }
    activityView = updated
    return updated
  }

  public func writeClipboard(_ text: String) throws {
    _ = try requestClipboard(operation: "write", text: text)
  }

  public func readClipboard() throws -> String? {
    try requestClipboard(operation: "read", text: nil)
  }

  public func writeStorage(_ text: String, at path: String) throws {
    _ = try requestStorage(operation: "write", path: path, text: text)
  }

  public func readStorage(at path: String) throws -> String? {
    try requestStorage(operation: "read", path: path, text: nil)
  }

  public func deleteStorage(at path: String) throws {
    _ = try requestStorage(operation: "delete", path: path, text: nil)
  }

  deinit {
    try? inputPipe?.fileHandleForWriting.close()
  }

  private func readEvent(from handle: FileHandle) throws -> RuntimeSessionEventEnvelope {
    while true {
      if let newlineIndex = outputBuffer.firstIndex(of: 0x0A) {
        let response = outputBuffer.prefix(upTo: newlineIndex)
        outputBuffer.removeSubrange(...newlineIndex)
        guard response.isEmpty == false else {
          continue
        }
        do {
          return try JSONDecoder().decode(RuntimeSessionEventEnvelope.self, from: response)
        } catch {
          throw RustRuntimeSessionError.invalidResponse
        }
      }

      var descriptor = pollfd(fd: handle.fileDescriptor, events: Int16(POLLIN), revents: 0)
      let timeout: Int32 = activityView == nil ? 100_000 : 9_000
      guard poll(&descriptor, 1, timeout) > 0 else {
        terminateProcess()
        throw RustRuntimeSessionError.runtimeFailed
      }
      let chunk = handle.availableData
      guard chunk.isEmpty == false else {
        throw RustRuntimeSessionError.runtimeFailed
      }
      outputBuffer.append(chunk)
      if outputBuffer.count > 1_048_576 && !outputBuffer.prefix(1_048_576).contains(0x0A) {
        // A writer blocked on a full pipe cannot read a shutdown command.
        terminateProcess()
        throw RustRuntimeSessionError.invalidResponse
      }
    }
  }

  private func sendCommand(_ command: String) throws {
    let request = Data("{\"command\":\"\(command)\"}\n".utf8)
    do {
      guard let inputPipe else {
        throw RustRuntimeSessionError.runtimeFailed
      }
      try inputPipe.fileHandleForWriting.write(contentsOf: request)
    } catch {
      throw RustRuntimeSessionError.runtimeFailed
    }
  }

  private func requestClipboard(operation: String, text: String?) throws -> String? {
    let requestID = UUID().uuidString
    let request = RuntimeClipboardRequest(
      command: "clipboard",
      requestId: requestID,
      clipboard: RuntimeClipboardOperation(operation: operation, text: text)
    )
    let data = try JSONEncoder().encode(request) + Data("\n".utf8)
    guard let inputPipe else {
      throw RustRuntimeSessionError.runtimeFailed
    }
    try inputPipe.fileHandleForWriting.write(contentsOf: data)
    guard let outputPipe else {
      throw RustRuntimeSessionError.runtimeFailed
    }
    let response = try readEvent(from: outputPipe.fileHandleForReading)
    if response.event == "error" {
      throw RustRuntimeSessionError.rejected(code: response.error?.code ?? "unknown")
    }
    guard response.event == "clipboard",
      response.requestId == requestID,
      response.clipboard?.operation == operation
    else {
      throw RustRuntimeSessionError.invalidResponse
    }
    return response.clipboard?.text
  }

  private func requestStorage(operation: String, path: String, text: String?) throws -> String? {
    let requestID = UUID().uuidString
    let request = RuntimeStorageRequest(
      command: "storage",
      requestId: requestID,
      storage: RuntimeStorageOperation(operation: operation, path: path, text: text)
    )
    let data = try JSONEncoder().encode(request) + Data("\n".utf8)
    guard let inputPipe else {
      throw RustRuntimeSessionError.runtimeFailed
    }
    try inputPipe.fileHandleForWriting.write(contentsOf: data)
    guard let outputPipe else {
      throw RustRuntimeSessionError.runtimeFailed
    }
    let response = try readEvent(from: outputPipe.fileHandleForReading)
    if response.event == "error" {
      throw RustRuntimeSessionError.rejected(code: response.error?.code ?? "unknown")
    }
    guard response.event == "storage",
      response.requestId == requestID,
      response.storage?.operation == operation,
      response.storage?.path == path
    else {
      throw RustRuntimeSessionError.invalidResponse
    }
    return response.storage?.text
  }

  private func terminateProcess() {
    if let process, process.isRunning {
      try? outputPipe?.fileHandleForReading.close()
      process.terminate()
      process.waitUntilExit()
    }
    clearResources()
  }

  private func clearResources() {
    activityState = nil
    activityView = nil
    try? inputPipe?.fileHandleForWriting.close()
    try? outputPipe?.fileHandleForReading.close()
    outputBuffer.removeAll(keepingCapacity: true)
    inputPipe = nil
    outputPipe = nil
    process = nil
  }
}

private struct RuntimeSessionEventEnvelope: Decodable {
  let event: String
  let requestId: String?
  let data: RuntimeSessionDataEnvelope?
  let activity: RuntimeActivityStateEnvelope?
  let view: RuntimeViewNode?
  let error: RuntimeSessionErrorEnvelope?
  let ack: RuntimeAckEnvelope?
  let clipboard: RuntimeClipboardEnvelope?
  let storage: RuntimeStorageEnvelope?
}

private struct RuntimeInputRequest: Encodable {
  let command: String
  let requestId: String
  let input: RuntimeInputEvent
}

private struct RuntimeClipboardRequest: Encodable {
  let command: String
  let requestId: String
  let clipboard: RuntimeClipboardOperation
}

private struct RuntimeClipboardOperation: Encodable {
  let operation: String
  let text: String?
}

private struct RuntimeStorageRequest: Encodable {
  let command: String
  let requestId: String
  let storage: RuntimeStorageOperation
}

private struct RuntimeStorageOperation: Encodable {
  let operation: String
  let path: String
  let text: String?
}

private struct RuntimeAckEnvelope: Decodable {
  let kind: String
  let handled: Bool?
}

private struct RuntimeClipboardEnvelope: Decodable {
  let operation: String
  let text: String?
}

private struct RuntimeStorageEnvelope: Decodable {
  let operation: String
  let path: String
  let text: String?
}

private struct RuntimeSessionDataEnvelope: Decodable {
  let package: ApkPackageInfo
  let activity: RuntimeActivityInfo
  let launchActivity: String?
}

private struct RuntimeActivityStateEnvelope: Decodable {
  let className: String
  let state: String
}

private struct RuntimeSessionErrorEnvelope: Decodable {
  struct Startup: Decodable {
    let cause: String
  }

  let code: String
  let startup: Startup?

  var launchCode: String {
    if code == "application_startup_failed", let cause = startup?.cause,
      cause == "native_library_unsupported" || cause == "invalid_jni_call"
    {
      return cause
    }
    return code
  }
}
