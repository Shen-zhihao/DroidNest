import DroidNestCore
import SwiftUI

struct ContentView: View {
  @ObservedObject var model: AppModel
  @State private var isImporterPresented = false

  var body: some View {
    NavigationSplitView {
      List(model.artifacts) { artifact in
        HStack(spacing: 12) {
          Image(systemName: "shippingbox")
            .foregroundStyle(.tint)
          VStack(alignment: .leading, spacing: 2) {
            Text(artifact.displayName)
              .lineLimit(1)
            Text(ByteCountFormatter.string(fromByteCount: artifact.byteCount, countStyle: .file))
              .font(.caption)
              .foregroundStyle(.secondary)
          }
        }
        .padding(.vertical, 3)
      }
      .navigationTitle("DroidNest")
      .toolbar {
        ToolbarItem {
          Button {
            isImporterPresented = true
          } label: {
            Label("导入 APK", systemImage: "plus")
          }
        }
      }
    } detail: {
      if let artifact = model.artifacts.first {
        VStack(spacing: 16) {
          Image(systemName: "android.logo")
            .font(.system(size: 52))
            .foregroundStyle(.tint)
          Text(artifact.displayName)
            .font(.title2.weight(.semibold))
          Text("APK 已安全复制到 DroidNest 的应用目录。Android runtime 接入后，这里会变成应用窗口。")
            .multilineTextAlignment(.center)
            .foregroundStyle(.secondary)
            .frame(maxWidth: 420)
          Button("启动应用") {
            model.launch(artifact)
          }
          .buttonStyle(.borderedProminent)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .padding(32)
      } else {
        ContentUnavailableView(
          "还没有 Android 应用",
          systemImage: "shippingbox",
          description: Text("点击左上角的导入按钮，选择一个 APK 文件开始。")
        )
      }
    }
    .fileImporter(
      isPresented: $isImporterPresented,
      allowedContentTypes: model.supportedContentTypes,
      allowsMultipleSelection: true,
      onCompletion: model.importPackages
    )
    .safeAreaInset(edge: .bottom) {
      if let notice = model.notice {
        Text(notice)
          .font(.callout)
          .foregroundStyle(.secondary)
          .frame(maxWidth: .infinity, alignment: .leading)
          .padding(.horizontal, 16)
          .padding(.vertical, 8)
          .background(.bar)
      }
    }
  }
}
