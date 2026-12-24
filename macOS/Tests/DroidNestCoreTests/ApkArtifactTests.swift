import Foundation
import Testing

@testable import DroidNestCore

struct ApkArtifactTests {
  @Test
  func inspectsSupportedPackage() throws {
    let url = FileManager.default.temporaryDirectory.appendingPathComponent("sample.apk")
    try Data("apk".utf8).write(to: url)
    defer { try? FileManager.default.removeItem(at: url) }

    let artifact = try inspectApk(at: url)

    #expect(artifact.fileName == "sample.apk")
    #expect(artifact.displayName == "sample")
    #expect(artifact.byteCount == 3)
  }

  @Test
  func rejectsUnsupportedPackage() throws {
    let url = FileManager.default.temporaryDirectory.appendingPathComponent("sample.zip")
    try Data("zip".utf8).write(to: url)
    defer { try? FileManager.default.removeItem(at: url) }

    #expect(throws: ApkArtifactError.unsupportedFileType) {
      try inspectApk(at: url)
    }
  }
}
