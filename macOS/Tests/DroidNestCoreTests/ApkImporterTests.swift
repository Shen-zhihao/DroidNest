import Foundation
import Testing

@testable import DroidNestCore

private struct StubInspector: ApkPackageInspecting {
  let result: Result<ApkPackageInfo, ApkInspectionError>

  func inspectApk(at url: URL) throws -> ApkPackageInfo {
    try result.get()
  }
}

struct ApkImporterTests {
  private let sampleInfo = ApkPackageInfo(
    packageName: "com.example.demo",
    versionCode: 7,
    versionName: "0.7.0",
    abis: ["arm64-v8a"],
    permissions: ["android.permission.INTERNET"]
  )

  @Test
  func copiesPackageIntoImportsDirectoryAndReturnsInspectedArtifact() throws {
    let directory = try TemporaryDirectory()
    let sourceURL = try directory.writeFile(
      "source/demo.apk", contents: Data("apk-bytes".utf8))
    let importsDirectory = directory.url.appendingPathComponent("imports", isDirectory: true)
    let importer = ApkImporter(
      inspector: StubInspector(result: .success(sampleInfo)),
      importsDirectory: importsDirectory
    )

    let artifact = try importer.importPackage(from: sourceURL)

    let importedURL = URL(fileURLWithPath: artifact.sourcePath)
    #expect(importedURL.deletingLastPathComponent().path == importsDirectory.path)
    #expect(importedURL.lastPathComponent.hasSuffix("-demo.apk"))
    #expect(FileManager.default.fileExists(atPath: importedURL.path))
    #expect(try Data(contentsOf: importedURL) == Data("apk-bytes".utf8))
    #expect(artifact.fileName == "demo.apk")
    #expect(artifact.displayName == "demo")
    #expect(artifact.byteCount == 9)
    #expect(artifact.packageInfo == sampleInfo)
  }

  @Test
  func removesCopiedPackageWhenInspectionFails() throws {
    let directory = try TemporaryDirectory()
    let sourceURL = try directory.writeFile(
      "source/broken.apk", contents: Data("broken".utf8))
    let importsDirectory = directory.url.appendingPathComponent("imports", isDirectory: true)
    let importer = ApkImporter(
      inspector: StubInspector(result: .failure(.rejected(code: "manifest_invalid"))),
      importsDirectory: importsDirectory
    )

    do {
      _ = try importer.importPackage(from: sourceURL)
      Issue.record("expected inspection failure")
    } catch let error as ApkInspectionError {
      #expect(error == .rejected(code: "manifest_invalid"))
    }

    let remainingFiles =
      (try? FileManager.default.contentsOfDirectory(atPath: importsDirectory.path)) ?? []
    #expect(remainingFiles.isEmpty)
    #expect(FileManager.default.fileExists(atPath: sourceURL.path))
  }

  @Test
  func rejectsUnsupportedExtensionBeforeCopying() throws {
    let directory = try TemporaryDirectory()
    let sourceURL = try directory.writeFile(
      "source/bundle.xapk", contents: Data("bundle".utf8))
    let importsDirectory = directory.url.appendingPathComponent("imports", isDirectory: true)
    let importer = ApkImporter(
      inspector: StubInspector(result: .success(sampleInfo)),
      importsDirectory: importsDirectory
    )

    #expect(throws: ApkArtifactError.unsupportedFileType) {
      try importer.importPackage(from: sourceURL)
    }
    #expect(FileManager.default.fileExists(atPath: importsDirectory.path) == false)
  }

  @Test
  func rejectsMissingSourcePackage() throws {
    let directory = try TemporaryDirectory()
    let missingURL = directory.url.appendingPathComponent("source/missing.apk")
    let importsDirectory = directory.url.appendingPathComponent("imports", isDirectory: true)
    let importer = ApkImporter(
      inspector: StubInspector(result: .success(sampleInfo)),
      importsDirectory: importsDirectory
    )

    #expect(throws: ApkArtifactError.fileDoesNotExist) {
      try importer.importPackage(from: missingURL)
    }
  }
}
