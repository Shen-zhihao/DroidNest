import AppKit
import DroidNestCore
import SwiftUI

struct ActivityWindowView: View {
  @ObservedObject var model: AppModel
  let artifactID: ApkArtifact.ID
  @State private var confirmWebChange = false

  private var webEnabled: Bool { model.webSessions.contains(artifactID) }

  var body: some View {
    Group {
      if model.starting.contains(artifactID) {
        ProgressView("正在重新启动应用…")
      } else if let runtimeView = model.runtimeView(for: artifactID) {
        RuntimeViewRenderer(node: runtimeView) { input in
          model.sendInput(input, to: artifactID)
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
        model.sendInput(input, to: artifactID)
      }
    }
    .navigationTitle(
      model.artifacts.first(where: { $0.id == artifactID })?.displayName ?? "Android Activity"
    )
    .onDisappear { model.closeActivity(artifactID) }
    .task(id: webEnabled) {
      guard webEnabled else { return }
      while !Task.isCancelled {
        do { try await Task.sleep(for: .milliseconds(500)) } catch { return }
        if !Task.isCancelled && webEnabled {
          model.sendInput(RuntimeInputEvent(kind: "refresh"), to: artifactID)
        }
      }
    }
    .alert(webEnabled ? "重启并离线运行？" : "允许 Airhand 本次联网？", isPresented: $confirmWebChange) {
      Button("取消", role: .cancel) {}
      Button(webEnabled ? "离线重启" : "联网重启") {
        let enable = !webEnabled
        Task { await model.changeWebAccess(for: artifactID, enabled: enable) }
      }
    } message: {
      if webEnabled {
        Text("离线重启会结束本次会话并清空已输入的内容。")
      } else {
        Text("重启会清空已输入的内容。本次联网仅放行 TCP 443，请仅使用测试账号。独立设备授权、登录和远控仍待验收。关闭窗口后会话将清除，下次默认离线。")
      }
    }
    .toolbar {
      ToolbarItem(placement: .principal) {
        if case .frame = model.runtimeView(for: artifactID) {
          Button(
            webEnabled ? "联网测试" : "离线预览", systemImage: webEnabled ? "network" : "network.slash"
          ) {
            confirmWebChange = true
          }
          .labelStyle(.titleAndIcon)
          .help(webEnabled ? "重启并离线运行" : "允许本次联网测试")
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
