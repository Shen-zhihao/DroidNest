import Foundation

final class TemporaryDirectory {
  let url: URL

  init() throws {
    url = FileManager.default.temporaryDirectory.appendingPathComponent(
      "droidnest-core-tests-\(UUID().uuidString)", isDirectory: true)
    try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
  }

  deinit {
    try? FileManager.default.removeItem(at: url)
  }

  func writeFile(_ name: String, contents: Data) throws -> URL {
    let fileURL = url.appendingPathComponent(name)
    try FileManager.default.createDirectory(
      at: fileURL.deletingLastPathComponent(), withIntermediateDirectories: true)
    try contents.write(to: fileURL)
    return fileURL
  }

  func writeExecutable(_ name: String, script: String) throws -> URL {
    let fileURL = try writeFile(name, contents: Data(script.utf8))
    try FileManager.default.setAttributes(
      [.posixPermissions: 0o755], ofItemAtPath: fileURL.path)
    return fileURL
  }
}
