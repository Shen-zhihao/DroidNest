import Foundation
import Testing

@testable import DroidNestCore

struct ApkArtifactTests {
  @Test
  func inspectsSupportedApkFile() throws {
    let directory = try TemporaryDirectory()
    let url = try directory.writeFile("sample.apk", contents: Data("apk".utf8))

    let fileInfo = try inspectApkFile(at: url)

    #expect(fileInfo.fileName == "sample.apk")
    #expect(fileInfo.byteCount == 3)
  }

  @Test
  func rejectsUnsupportedPackage() throws {
    let directory = try TemporaryDirectory()

    for name in ["sample.zip", "sample.xapk", "sample.apks", "sample.apkm"] {
      let url = try directory.writeFile(name, contents: Data("package".utf8))
      #expect(throws: ApkArtifactError.unsupportedFileType) {
        try inspectApkFile(at: url)
      }
    }
  }

  @Test
  func rejectsMissingAndDirectoryPackages() throws {
    let directory = try TemporaryDirectory()
    let missingURL = directory.url.appendingPathComponent("missing.apk")

    #expect(throws: ApkArtifactError.fileDoesNotExist) {
      try inspectApkFile(at: missingURL)
    }

    let folderURL = directory.url.appendingPathComponent("folder.apk", isDirectory: true)
    try FileManager.default.createDirectory(at: folderURL, withIntermediateDirectories: true)

    #expect(throws: ApkArtifactError.fileIsNotRegular) {
      try inspectApkFile(at: folderURL)
    }
  }

  @Test
  func artifactDisplayNameStripsExtension() {
    let packageInfo = ApkPackageInfo(
      packageName: "com.example.notes",
      versionCode: 42,
      versionName: "1.2.3",
      abis: ["arm64-v8a"],
      permissions: ["android.permission.INTERNET"]
    )
    let artifact = ApkArtifact(
      sourcePath: "/tmp/sample.apk",
      fileName: "sample.apk",
      byteCount: 128,
      packageInfo: packageInfo
    )

    #expect(artifact.displayName == "sample")
    #expect(artifact.packageInfo == packageInfo)
  }
}
