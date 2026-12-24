import SwiftUI

@main
struct DroidNestApp: App {
  @StateObject private var model = AppModel()

  var body: some Scene {
    WindowGroup("DroidNest") {
      ContentView(model: model)
        .frame(minWidth: 720, minHeight: 460)
    }
    .windowResizability(.contentSize)
  }
}
