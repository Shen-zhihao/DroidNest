import AppKit
import Foundation

@MainActor
final class DroidNestAppDelegate: NSObject, NSApplicationDelegate {
  private var openHandler: (([URL]) -> Void)?
  private var pendingRequests: [[URL]] = []

  func configureOpenHandler(_ handler: @escaping ([URL]) -> Void) {
    openHandler = handler
    // Each Finder event should launch its own first successfully imported APK.
    let requests = pendingRequests
    pendingRequests.removeAll()
    for urls in requests {
      handler(urls)
    }
  }

  func application(_ application: NSApplication, open urls: [URL]) {
    handleOpen(urls)
  }

  func application(_ application: NSApplication, openFile filename: String) -> Bool {
    handleOpen([URL(fileURLWithPath: filename)])
    return true
  }

  private func handleOpen(_ urls: [URL]) {
    guard urls.isEmpty == false else {
      return
    }
    if let openHandler {
      openHandler(urls)
    } else {
      pendingRequests.append(urls)
    }
  }
}
