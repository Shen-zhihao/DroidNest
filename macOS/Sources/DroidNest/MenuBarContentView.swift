import DroidNestCore
import SwiftUI

struct MenuBarContentView: View {
  @ObservedObject var model: AppModel
  @Environment(\.openWindow) private var openWindow

  var body: some View {
    if model.artifacts.isEmpty {
      Text("尚未安装 APK")
    } else {
      ForEach(model.artifacts) { artifact in
        Button {
          Task {
            await model.openArtifact(artifact)
            if model.runtimeView(for: artifact.id) != nil {
              openWindow(value: artifact.id)
            }
          }
        } label: {
          HStack {
            Text(artifact.displayName)
            Spacer()
            if model.isRuntimeRunning(for: artifact) {
              Image(systemName: "checkmark.circle.fill")
                .foregroundStyle(.green)
            }
          }
        }
      }
    }

    Divider()

    Button("打开 DroidNest") {
      openWindow(id: "main")
    }

    Button("退出 DroidNest") {
      NSApplication.shared.terminate(nil)
    }
  }
}
