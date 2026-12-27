import Foundation
import Testing

@testable import DroidNestCore

struct RuntimeExecutableLocatorTests {
  @Test
  func packagedAppCannotSubstituteAnExternalHelper() throws {
    let directory = try TemporaryDirectory()
    let other = try directory.writeExecutable("other", script: "#!/bin/sh\nexit 0\n")
    let bundle = directory.url.appendingPathComponent("DroidNest.app")
    let locator = RuntimeExecutableLocator(
      environment: ["DROIDNEST_RUNTIME_PATH": other.path],
      executableURL: bundle.appendingPathComponent("Contents/MacOS/DroidNest"),
      bundleURL: bundle, currentDirectoryURL: directory.url)
    #expect(locator.locate() == nil)
    let helper = try directory.writeExecutable(
      "DroidNest.app/Contents/Helpers/droidnest-runtime", script: "#!/bin/sh\nexit 0\n")
    #expect(locator.locate() == helper)
  }

  @Test
  func usesEnvironmentOverrideWhenExecutable() throws {
    let directory = try TemporaryDirectory()
    let runtimeURL = try directory.writeExecutable(
      "custom-runtime", script: "#!/bin/sh\nexit 0\n")

    let locator = RuntimeExecutableLocator(
      environment: ["DROIDNEST_RUNTIME_PATH": runtimeURL.path],
      executableURL: directory.url.appendingPathComponent("DroidNest"),
      bundleURL: nil,
      currentDirectoryURL: directory.url
    )

    #expect(locator.locate()?.path == runtimeURL.path)
  }

  @Test
  func treatsInvalidEnvironmentOverrideAsUnavailable() throws {
    let directory = try TemporaryDirectory()
    let notExecutableURL = try directory.writeFile("runtime", contents: Data("plain".utf8))
    _ = try directory.writeExecutable(
      "repo/runtime/target/debug/droidnest-runtime", script: "#!/bin/sh\nexit 0\n")

    let locator = RuntimeExecutableLocator(
      environment: ["DROIDNEST_RUNTIME_PATH": notExecutableURL.path],
      executableURL: directory.url.appendingPathComponent("repo/macOS/DroidNest"),
      bundleURL: nil,
      currentDirectoryURL: directory.url.appendingPathComponent("repo/macOS")
    )

    #expect(locator.locate() == nil)
  }

  @Test
  func prefersBundledHelperOverRepositoryBuilds() throws {
    let directory = try TemporaryDirectory()
    let appBundleURL = directory.url.appendingPathComponent("DroidNest.app")
    let helperURL = try directory.writeExecutable(
      "DroidNest.app/Contents/Helpers/droidnest-runtime",
      script: "#!/bin/sh\nexit 0\n"
    )
    _ = try directory.writeExecutable(
      "repo/runtime/target/release/droidnest-runtime",
      script: "#!/bin/sh\nexit 0\n"
    )

    let locator = RuntimeExecutableLocator(
      environment: [:],
      executableURL: directory.url.appendingPathComponent("repo/macOS/.build/debug/DroidNest"),
      bundleURL: appBundleURL,
      currentDirectoryURL: directory.url.appendingPathComponent("repo/macOS")
    )

    #expect(locator.locate()?.path == helperURL.path)
  }

  @Test
  func selectsNewestRepositoryBuild() throws {
    let directory = try TemporaryDirectory()
    let debugURL = try directory.writeExecutable(
      "repo/runtime/target/debug/droidnest-runtime",
      script: "#!/bin/sh\nexit 0\n"
    )
    let releaseURL = try directory.writeExecutable(
      "repo/runtime/target/release/droidnest-runtime",
      script: "#!/bin/sh\nexit 0\n"
    )
    let oldDate = Date(timeIntervalSince1970: 1_000)
    let newDate = Date(timeIntervalSince1970: 2_000)

    try FileManager.default.setAttributes(
      [.modificationDate: oldDate], ofItemAtPath: debugURL.path)
    try FileManager.default.setAttributes(
      [.modificationDate: newDate], ofItemAtPath: releaseURL.path)

    let locator = RuntimeExecutableLocator(
      environment: [:],
      executableURL: directory.url.appendingPathComponent("repo/macOS/.build/debug/DroidNest"),
      bundleURL: nil,
      currentDirectoryURL: directory.url
    )
    #expect(locator.locate()?.path == releaseURL.path)

    try FileManager.default.setAttributes(
      [.modificationDate: newDate], ofItemAtPath: debugURL.path)
    try FileManager.default.setAttributes(
      [.modificationDate: oldDate], ofItemAtPath: releaseURL.path)
    #expect(locator.locate()?.path == debugURL.path)
  }

  @Test
  func findsRuntimeFromCurrentDirectoryAncestors() throws {
    let directory = try TemporaryDirectory()
    let runtimeURL = try directory.writeExecutable(
      "repo/runtime/target/debug/droidnest-runtime",
      script: "#!/bin/sh\nexit 0\n"
    )

    let locator = RuntimeExecutableLocator(
      environment: [:],
      executableURL: directory.url.appendingPathComponent("unrelated/DroidNest"),
      bundleURL: nil,
      currentDirectoryURL: directory.url.appendingPathComponent("repo/macOS")
    )

    #expect(locator.locate()?.path == runtimeURL.path)
  }

  @Test
  func returnsNilWhenNoExecutableRuntimeExists() throws {
    let directory = try TemporaryDirectory()
    let nonExecutableRuntime = try directory.writeFile(
      "repo/runtime/target/debug/droidnest-runtime", contents: Data("plain".utf8))
    _ = nonExecutableRuntime

    let locator = RuntimeExecutableLocator(
      environment: [:],
      executableURL: directory.url.appendingPathComponent("repo/macOS/DroidNest"),
      bundleURL: nil,
      currentDirectoryURL: directory.url.appendingPathComponent("repo/macOS")
    )

    #expect(locator.locate() == nil)
  }
}
