import AppKit
import Foundation

@MainActor
final class DroidNestAppDelegate: NSObject, NSApplicationDelegate {
  private var openHandler: (([URL]) -> Void)?
  private var pendingURLs: [URL] = []

  func configureOpenHandler(_ handler: @escaping ([URL]) -> Void) {
    openHandler = handler
    guard pendingURLs.isEmpty == false else {
      return
    }
    let urls = pendingURLs
    pendingURLs.removeAll()
    handler(urls)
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
      pendingURLs.append(contentsOf: urls)
    }
  }
}
