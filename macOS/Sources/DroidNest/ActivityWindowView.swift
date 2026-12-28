import AppKit
import DroidNestCore
import SwiftUI

extension RuntimeNetworkMode {
  var title: String {
    switch self {
    case .offline: "离线预览"
    case .web: "仅 HTTPS"
    case .relay: "受限中继"
    }
  }

  var confirmationMessage: String {
    let scope: String
    switch self {
    case .offline: return "重启会清空本次输入，并关闭网络访问。"
    case .web: scope = "本次仅允许 TCP 443。"
    case .relay: scope = "本次允许 TCP 443，UDP 4433 仅限原包指定的中继。"
    }
    return scope + "重启会清空本次输入。联网权限随关窗失效，下次默认离线。请仅用测试账号。登录和远程设备授权需另行完成。"
  }
}

struct ActivityWindowView: View {
  @ObservedObject var model: AppModel
  let artifactID: ApkArtifact.ID
  @State private var pendingChange: NetworkChange?

  private struct NetworkChange: Identifiable {
    let session: FrameSessionAccess
    let target: RuntimeNetworkMode
    var id: UUID { session.sessionID }
  }

  var body: some View {
    let access = model.frameAccess(for: artifactID)
    Group {
      if model.starting.contains(artifactID) {
        ProgressView("正在重新启动应用…")
      } else if let runtimeView = model.runtimeView(for: artifactID) {
        RuntimeViewRenderer(node: runtimeView) { input in
          model.sendInput(input, to: artifactID, from: access)
        }
      } else {
        ContentUnavailableView(
          "Activity 已停止",
          systemImage: "rectangle.slash",
          description: Text("从 DroidNest 应用详情中重新启动运行时。")
        )
      }
    }
    .frame(maxWidth: .infinity, maxHeight: .infinity)
    .background(Color(nsColor: .windowBackgroundColor))
    .background {
      KeyboardEventCapture { input in
        model.sendInput(input, to: artifactID, from: access)
      }
    }
    .navigationTitle(
      model.artifacts.first(where: { $0.id == artifactID })?.displayName ?? "Android Activity"
    )
    .onDisappear {
      pendingChange = nil
      model.closeActivity(artifactID)
    }
    .onChange(of: access) { pendingChange = nil }
    .task(id: access) {
      guard let access, access.mode != .offline else { return }
      let interval = Duration.milliseconds(access.mode == .relay ? 100 : 500)
      while !Task.isCancelled {
        do { try await Task.sleep(for: interval) } catch { return }
        guard !Task.isCancelled else { return }
        model.sendInput(RuntimeInputEvent(kind: "refresh"), to: artifactID, from: access)
      }
    }
    .alert(item: $pendingChange) { change in
      Alert(
        title: Text("以“\(change.target.title)”模式重启 Airhand？"),
        message: Text(change.target.confirmationMessage),
        primaryButton: .destructive(Text("确认重启")) {
          Task {
            await model.changeNetworkMode(
              for: artifactID, from: change.session, to: change.target)
          }
        },
        secondaryButton: .cancel(Text("取消"))
      )
    }
    .toolbar {
      ToolbarItem(placement: .principal) {
        if let access {
          Menu {
            ForEach(RuntimeNetworkMode.allCases, id: \.self) { mode in
              Button(mode.title) {
                pendingChange = NetworkChange(session: access, target: mode)
              }
              .disabled(mode == access.mode)
            }
          } label: {
            Label(
              access.mode.title, systemImage: access.mode == .offline ? "network.slash" : "network")
          }
          .labelStyle(.titleAndIcon)
          .help("切换网络模式并重启 Airhand")
        } else if let activity = model.runtimeActivityInfo(for: artifactID) {
          Text(activity.className)
            .font(.callout.monospaced())
            .foregroundStyle(.secondary)
            .lineLimit(1)
        } else {
          Text("Android Activity")
            .font(.callout)
            .foregroundStyle(.secondary)
        }
      }
    }
  }
}

private struct KeyboardEventCapture: NSViewRepresentable {
  let onInput: (RuntimeInputEvent) -> Void

  func makeNSView(context: Context) -> KeyboardCaptureNSView {
    KeyboardCaptureNSView(onInput: onInput)
  }

  func updateNSView(_ nsView: KeyboardCaptureNSView, context: Context) {
    nsView.onInput = onInput
    nsView.requestFocus()
  }
}

final class KeyboardCaptureNSView: NSView {
  var onInput: (RuntimeInputEvent) -> Void

  init(onInput: @escaping (RuntimeInputEvent) -> Void) {
    self.onInput = onInput
    super.init(frame: .zero)
  }

  required init?(coder: NSCoder) {
    nil
  }

  override var acceptsFirstResponder: Bool {
    true
  }

  override func viewDidMoveToWindow() {
    super.viewDidMoveToWindow()
    requestFocus()
  }

  override func becomeFirstResponder() -> Bool {
    true
  }

  override func keyDown(with event: NSEvent) {
    sendKeyEvent(event, kind: "keyDown")
  }

  override func keyUp(with event: NSEvent) {
    sendKeyEvent(event, kind: "keyUp")
  }

  func requestFocus() {
    guard let window else {
      return
    }
    DispatchQueue.main.async { [weak self, weak window] in
      guard let self, let window, window.firstResponder !== self else {
        return
      }
      window.makeFirstResponder(self)
    }
  }

  private func sendKeyEvent(_ event: NSEvent, kind: String) {
    onInput(
      RuntimeInputEvent(
        kind: kind,
        key: Self.keyName(for: event),
        modifiers: Self.modifierNames(for: event.modifierFlags)
      )
    )
  }

  private static func keyName(for event: NSEvent) -> String? {
    if let characters = event.charactersIgnoringModifiers, characters.isEmpty == false {
      return characters
    }
    switch event.keyCode {
    case 36:
      return "enter"
    case 48:
      return "tab"
    case 49:
      return "space"
    case 51:
      return "backspace"
    case 53:
      return "escape"
    case 123:
      return "left"
    case 124:
      return "right"
    case 125:
      return "down"
    case 126:
      return "up"
    default:
      return nil
    }
  }

  private static func modifierNames(for flags: NSEvent.ModifierFlags) -> [String] {
    var modifiers: [String] = []
    if flags.contains(.shift) {
      modifiers.append("shift")
    }
    if flags.contains(.control) {
      modifiers.append("control")
    }
    if flags.contains(.option) {
      modifiers.append("option")
    }
    if flags.contains(.command) {
      modifiers.append("command")
    }
    if flags.contains(.capsLock) {
      modifiers.append("capsLock")
    }
    if flags.contains(.function) {
      modifiers.append("function")
    }
    return modifiers
  }
}

private struct RuntimeViewRenderer: View {
  let node: RuntimeViewNode
  let onInput: (RuntimeInputEvent) -> Void
  let usesDefaultPadding: Bool

  init(
    node: RuntimeViewNode,
    onInput: @escaping (RuntimeInputEvent) -> Void,
    usesDefaultPadding: Bool = true
  ) {
    self.node = node
    self.onInput = onInput
    self.usesDefaultPadding = usesDefaultPadding
  }

  static func tap(at location: CGPoint, in size: CGSize, width: Int, height: Int)
    -> RuntimeInputEvent?
  {
    guard location.x >= 0, location.y >= 0, location.x < size.width, location.y < size.height
    else { return nil }
    return RuntimeInputEvent(
      kind: "tap", x: Int(location.x / size.width * CGFloat(width)),
      y: Int(location.y / size.height * CGFloat(height)))
  }

  var body: some View {
    switch node {
    case .empty:
      EmptyView()
    case .frame(_, let width, let height, let png):
      if let image = NSImage(data: png) {
        Image(nsImage: image)
          .resizable()
          .aspectRatio(CGFloat(width) / CGFloat(height), contentMode: .fit)
          .overlay {
            GeometryReader { proxy in
              Color.clear.contentShape(Rectangle())
                .onTapGesture { location in
                  if let input = Self.tap(
                    at: location, in: proxy.size, width: width, height: height)
                  {
                    onInput(input)
                  }
                }
            }
          }
      }
    case .text(let text):
      Text(text)
        .font(.title2)
        .multilineTextAlignment(.center)
        .textSelection(.enabled)
        .padding(usesDefaultPadding ? 32 : 0)
    case .diagnostic(let title, let detail, _):
      VStack(spacing: 12) {
        Image(systemName: "exclamationmark.triangle")
          .font(.system(size: 32))
          .foregroundStyle(.orange)
        Text(title)
          .font(.title2.weight(.semibold))
        Text(detail)
          .font(.callout)
          .foregroundStyle(.secondary)
          .multilineTextAlignment(.center)
          .textSelection(.enabled)
      }
      .padding(32)
    case .button(let text, let targetID):
      Button(text) {
        onInput(RuntimeInputEvent(kind: "click", targetID: targetID))
      }
      .disabled(targetID == nil)
      .buttonStyle(.borderedProminent)
      .padding(usesDefaultPadding ? 12 : 0)
    case .image(let systemName):
      Image(systemName: systemName)
        .font(.system(size: 36, weight: .medium))
        .frame(width: 64, height: 64)
    case .column(let children, let spacing, let padding):
      VStack(alignment: .leading, spacing: CGFloat(spacing)) {
        ForEach(Array(children.enumerated()), id: \.offset) { _, child in
          RuntimeViewRenderer(
            node: child,
            onInput: onInput,
            usesDefaultPadding: false
          )
        }
      }
      .padding(CGFloat(padding))
    case .row(let children, let spacing, let padding):
      HStack(spacing: CGFloat(spacing)) {
        ForEach(Array(children.enumerated()), id: \.offset) { _, child in
          RuntimeViewRenderer(
            node: child,
            onInput: onInput,
            usesDefaultPadding: false
          )
        }
      }
      .padding(CGFloat(padding))
    case .scroll(let child, let padding):
      ScrollView {
        RuntimeViewRenderer(
          node: child,
          onInput: onInput,
          usesDefaultPadding: false
        )
        .padding(CGFloat(padding))
      }
    case .spacer(let width, let height):
      Spacer()
        .frame(
          width: width == 0 ? nil : CGFloat(width), height: height == 0 ? nil : CGFloat(height))
    case .layout(let child, let width, let height, let padding):
      RuntimeViewRenderer(
        node: child,
        onInput: onInput,
        usesDefaultPadding: false
      )
      .frame(width: width.pointValue)
      .frame(height: height.pointValue)
      .frame(
        maxWidth: width == .matchParent ? .infinity : nil,
        maxHeight: height == .matchParent ? .infinity : nil
      )
      .padding(CGFloat(padding))
    }
  }
}

extension RuntimeLayoutDimension {
  fileprivate var pointValue: CGFloat? {
    if case .dp(let value) = self {
      return CGFloat(value)
    }
    return nil
  }
}
