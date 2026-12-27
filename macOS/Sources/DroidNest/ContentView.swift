import DroidNestCore
import SwiftUI
import UniformTypeIdentifiers

struct ContentView: View {
  @ObservedObject var model: AppModel
  @State private var isImporterPresented = false
  @State private var isDropTargeted = false
  @Environment(\.openWindow) private var openWindow
  @Environment(\.dismissWindow) private var dismissWindow

  var body: some View {
    NavigationSplitView {
      List(selection: $model.selectedArtifactID) {
        ForEach(model.artifacts) { artifact in
          ApkListRow(artifact: artifact)
            .tag(artifact.id)
        }
      }
      .navigationTitle("DroidNest")
      .navigationSplitViewColumnWidth(min: 230, ideal: 270)
      .toolbar {
        ToolbarItem {
          if model.isImporting {
            ProgressView()
              .controlSize(.small)
              .help("正在解析 APK")
          }
        }
        ToolbarItem {
          Button {
            isImporterPresented = true
          } label: {
            Label("导入 APK", systemImage: "plus")
          }
          .disabled(model.isImporting)
          .help("导入 APK 文件")
        }
      }
    } detail: {
      if let artifact = model.selectedArtifact {
        ApkDetailView(
          artifact: artifact,
          isRuntimeRunning: model.isRuntimeRunning(for: artifact),
          onLaunch: {
            Task {
              await model.launch(artifact)
              if model.runtimeView(for: artifact.id) != nil {
                openWindow(value: artifact.id)
              } else {
                dismissWindow(value: artifact.id)
              }
            }
          },
          onRemove: {
            model.removeArtifact(artifact)
            dismissWindow(value: artifact.id)
          }
        )
        .overlay {
          if model.starting.contains(artifact.id) {
            ProgressView("正在启动应用…")
              .padding(20)
              .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 16))
          }
        }
      } else if model.artifacts.isEmpty {
        ContentUnavailableView(
          "还没有 Android 应用",
          systemImage: "shippingbox",
          description: Text("点击左上角的导入按钮，选择一个 APK 文件开始解析。")
        )
      } else {
        ContentUnavailableView(
          "选择一个应用",
          systemImage: "shippingbox",
          description: Text("从左侧列表中选择一个已导入的 APK 查看详情。")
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
        NoticeBar(notice: notice)
      }
    }
    .overlay {
      if isDropTargeted {
        RoundedRectangle(cornerRadius: 18, style: .continuous)
          .stroke(.tint, style: StrokeStyle(lineWidth: 3, dash: [8]))
          .background(.tint.opacity(0.08), in: RoundedRectangle(cornerRadius: 18))
          .overlay {
            Label("拖放 APK 到这里安装", systemImage: "arrow.down.doc")
              .font(.title3.weight(.semibold))
              .padding(18)
              .background(.regularMaterial, in: Capsule())
          }
          .padding(12)
          .allowsHitTesting(false)
      }
    }
    .onDrop(of: [UTType.fileURL.identifier], isTargeted: $isDropTargeted) { providers in
      Task { @MainActor in
        var urls: [URL] = []
        for provider in providers {
          let url: URL? = await withCheckedContinuation { continuation in
            _ = provider.loadObject(ofClass: URL.self) { object, _ in
              continuation.resume(returning: object)
            }
          }
          if let url {
            urls.append(url)
          }
        }
        model.importPackages(from: .success(urls), launchFirst: true)
      }
      return true
    }
    .onAppear {
      model.showImportedActivity = { [openWindow] id in openWindow(value: id) }
      model.closeReplacedActivity = { [dismissWindow] id in dismissWindow(value: id) }
    }
  }
}

private struct ApkListRow: View {
  let artifact: ApkArtifact

  var body: some View {
    HStack(spacing: 12) {
      Image(systemName: "shippingbox")
        .foregroundStyle(.tint)
      VStack(alignment: .leading, spacing: 3) {
        Text(artifact.displayName)
          .fontWeight(.medium)
          .lineLimit(1)
        Text(artifact.packageInfo.packageName)
          .font(.caption.monospaced())
          .foregroundStyle(.secondary)
          .lineLimit(1)
          .truncationMode(.middle)
        Text(summary)
          .font(.caption2)
          .foregroundStyle(.tertiary)
          .lineLimit(1)
      }
    }
    .padding(.vertical, 3)
  }

  private var summary: String {
    let sizeText = ByteCountFormatter.string(fromByteCount: artifact.byteCount, countStyle: .file)
    guard let abi = artifact.packageInfo.abis.first else {
      return sizeText
    }
    return "\(sizeText) · \(abi)"
  }
}

private struct NoticeBar: View {
  let notice: String

  var body: some View {
    Text(notice)
      .font(.callout)
      .foregroundStyle(.secondary)
      .frame(maxWidth: .infinity, alignment: .leading)
      .padding(.horizontal, 16)
      .padding(.vertical, 8)
      .background(.bar)
  }
}
