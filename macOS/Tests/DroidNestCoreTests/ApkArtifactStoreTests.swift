import Foundation
import Testing

@testable import DroidNestCore

struct ApkArtifactStoreTests {
  private let packageInfo = ApkPackageInfo(
    packageName: "com.example.notes",
    versionCode: 42,
    versionName: "1.2.3",
    abis: ["arm64-v8a"],
    permissions: ["android.permission.INTERNET"]
  )

  @Test
  func savesAndLoadsInstalledArtifacts() throws {
    let directory = try TemporaryDirectory()
    let store = ApkArtifactStore(
      fileURL: directory.url.appendingPathComponent("catalog/installed-apps.json")
    )
    let artifacts = [
      ApkArtifact(
        id: UUID(uuidString: "AAAAAAAA-AAAA-AAAA-AAAA-AAAAAAAAAAAA")!,
        sourcePath: "/tmp/example.apk",
        fileName: "example.apk",
        byteCount: 128,
        packageInfo: packageInfo
      )
    ]

    try store.save(artifacts)

    #expect(try store.load() == artifacts)
  }

  @Test
  func returnsEmptyCatalogWhenFileDoesNotExist() throws {
    let directory = try TemporaryDirectory()
    let store = ApkArtifactStore(
      fileURL: directory.url.appendingPathComponent("missing.json")
    )

    #expect(try store.load().isEmpty)
  }

  @Test
  func rejectsCorruptedCatalog() throws {
    let directory = try TemporaryDirectory()
    let fileURL = directory.url.appendingPathComponent("catalog.json")
    try Data("not json".utf8).write(to: fileURL)
    let store = ApkArtifactStore(fileURL: fileURL)

    #expect(throws: ApkArtifactStoreError.invalidCatalog) {
      try store.load()
    }
  }

  @Test
  func mergesSamePackageByDigestAndDeletesOnlyTheSupersededCopy() throws {
    let directory = try TemporaryDirectory()
    let store = ApkArtifactStore(
      fileURL: directory.url.appendingPathComponent("catalog.json")
    )
    let oldArtifact = ApkArtifact(
      id: UUID(uuidString: "AAAAAAAA-AAAA-AAAA-AAAA-AAAAAAAAAAAA")!,
      sourcePath: "/tmp/old.apk",
      fileName: "old.apk",
      byteCount: 10,
      packageInfo: packageInfo,
      sourceDigest: "old"
    )
    let newArtifact = ApkArtifact(
      id: UUID(uuidString: "BBBBBBBB-BBBB-BBBB-BBBB-BBBBBBBBBBBB")!,
      sourcePath: "/tmp/new.apk",
      fileName: "new.apk",
      byteCount: 20,
      packageInfo: packageInfo,
      sourceDigest: "new"
    )

    let result = store.merge([newArtifact], into: [oldArtifact])

    #expect(result.artifacts == [newArtifact])
    #expect(result.obsoleteSourcePaths == [oldArtifact.sourcePath])
  }

  @Test
  func keepsExistingCopyWhenImportedDigestMatches() throws {
    let directory = try TemporaryDirectory()
    let store = ApkArtifactStore(
      fileURL: directory.url.appendingPathComponent("catalog.json")
    )
    let oldArtifact = ApkArtifact(
      id: UUID(uuidString: "AAAAAAAA-AAAA-AAAA-AAAA-AAAAAAAAAAAA")!,
      sourcePath: "/tmp/old.apk",
      fileName: "old.apk",
      byteCount: 10,
      packageInfo: packageInfo,
      sourceDigest: "same"
    )
    let duplicateArtifact = ApkArtifact(
      id: UUID(uuidString: "BBBBBBBB-BBBB-BBBB-BBBB-BBBBBBBBBBBB")!,
      sourcePath: "/tmp/new.apk",
      fileName: "new.apk",
      byteCount: 10,
      packageInfo: packageInfo,
      sourceDigest: "same"
    )

    let result = store.merge([duplicateArtifact], into: [oldArtifact])

    #expect(result.artifacts == [oldArtifact])
    #expect(result.obsoleteSourcePaths == [duplicateArtifact.sourcePath])
  }
}
