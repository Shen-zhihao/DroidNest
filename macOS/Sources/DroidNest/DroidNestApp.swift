import AppKit
import SwiftUI
import UniformTypeIdentifiers

@main
struct DroidNestApp: App {
  @StateObject private var model = AppModel()
  @NSApplicationDelegateAdaptor(DroidNestAppDelegate.self) private var appDelegate

  var body: some Scene {
    WindowGroup("DroidNest", id: "main") {
      ContentView(model: model)
        .frame(minWidth: 720, minHeight: 460)
        .onAppear {
          appDelegate.configureOpenHandler { urls in
            model.importPackages(from: .success(urls), launchFirst: true)
          }
        }
    }
    .windowResizability(.contentSize)
    .commands {
      CommandGroup(after: .appSettings) {
        Button("设为 APK 默认打开方式…") {
          Task {
            let app = Bundle.main.bundleURL
            guard app.pathExtension == "app", let type = UTType(filenameExtension: "apk"),
              type.tags[.filenameExtension] == ["apk"]
            else {
              model.notice = "请先安装 DroidNest，再设置 APK 打开方式。"
              return
            }
            do {
              try await NSWorkspace.shared.setDefaultApplication(at: app, toOpen: type)
              let selected = NSWorkspace.shared.urlForApplication(toOpen: type)
              model.notice =
                selected?.resolvingSymlinksInPath() == app.resolvingSymlinksInPath()
                ? "已将 DroidNest 设为 APK 默认打开方式。"
                : "当前 APK 默认打开方式未更改。"
            } catch {
              model.notice = "未更改 APK 默认打开方式。"
            }
          }
        }
      }
    }

    WindowGroup("Android Activity", for: UUID.self) { $artifactID in
      if let artifactID {
        ActivityWindowView(model: model, artifactID: artifactID)
          .frame(minWidth: 360, minHeight: 480)
      } else {
        ContentUnavailableView("未选择应用", systemImage: "shippingbox")
      }
    }
    .defaultSize(width: 400, height: 780)

    MenuBarExtra {
      MenuBarContentView(model: model)
    } label: {
      Image(nsImage: DroidNestMark.menuIcon)
        .renderingMode(.template)
        .accessibilityLabel("DroidNest")
    }
  }
}
