import SwiftUI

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
            model.importPackages(from: .success(urls))
          }
        }
    }
    .windowResizability(.contentSize)

    Window("Android Activity", id: "android-activity") {
      ActivityWindowView(model: model)
        .frame(minWidth: 360, minHeight: 480)
    }
    .defaultSize(width: 420, height: 560)

    MenuBarExtra("DroidNest", systemImage: "shippingbox.fill") {
      MenuBarContentView(model: model)
    }
  }
}
