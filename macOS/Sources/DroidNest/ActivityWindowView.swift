import DroidNestCore
import SwiftUI

struct ActivityWindowView: View {
  @ObservedObject var model: AppModel
  let artifactID: ApkArtifact.ID

  var body: some View {
    Group {
      if let runtimeView = model.runtimeView(for: artifactID) {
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
    .toolbar {
      ToolbarItem(placement: .principal) {
        if let activity = model.runtimeActivityInfo(for: artifactID) {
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

private struct RuntimeViewRenderer: View {
  let node: RuntimeViewNode
  let onInput: (RuntimeInputEvent) -> Void

  var body: some View {
    switch node {
    case .text(let text):
      Text(text)
        .font(.title2)
        .multilineTextAlignment(.center)
        .textSelection(.enabled)
        .padding(32)
    case .diagnostic(let title, let detail):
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
    case .button(let text):
      Button(text) {
        onInput(RuntimeInputEvent(kind: "click"))
      }
        .buttonStyle(.borderedProminent)
        .padding(12)
    case .image(let systemName):
      Image(systemName: systemName)
        .font(.system(size: 36, weight: .medium))
        .frame(width: 64, height: 64)
    case .column(let children, let spacing, let padding):
      VStack(alignment: .leading, spacing: CGFloat(spacing)) {
        ForEach(Array(children.enumerated()), id: \.offset) { _, child in
          RuntimeViewRenderer(node: child, onInput: onInput)
        }
      }
      .padding(CGFloat(padding))
    case .row(let children, let spacing, let padding):
      HStack(spacing: CGFloat(spacing)) {
        ForEach(Array(children.enumerated()), id: \.offset) { _, child in
          RuntimeViewRenderer(node: child, onInput: onInput)
        }
      }
      .padding(CGFloat(padding))
    case .scroll(let child, let padding):
      ScrollView {
        RuntimeViewRenderer(node: child, onInput: onInput)
          .padding(CGFloat(padding))
      }
    case .spacer(let width, let height):
      Spacer()
        .frame(width: width == 0 ? nil : CGFloat(width), height: height == 0 ? nil : CGFloat(height))
    }
  }
}
