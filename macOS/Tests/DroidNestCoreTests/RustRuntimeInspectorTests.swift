import Foundation
import Testing

@testable import DroidNestCore

struct RustRuntimeInspectorTests {
  @Test
  func decodesSuccessfulResponseAndPassesInspectArguments() throws {
    let directory = try TemporaryDirectory()
    let apkURL = directory.url.appendingPathComponent("sample.apk")
    let script = """
      #!/bin/sh
      if [ "$1" != "inspect" ]; then
        exit 90
      fi
      if [ "$2" != "\(apkURL.path)" ]; then
        exit 91
      fi
      printf '%s\\n' '{"ok":true,"data":{"packageName":"com.example.demo","versionCode":42,"versionName":"1.2.3","abis":["arm64-v8a","x86_64"],"permissions":["android.permission.INTERNET","android.permission.CAMERA"]}}'
      """
    let runtimeURL = try directory.writeExecutable("droidnest-runtime", script: script)
    let inspector = RustRuntimeInspector(runtimeURL: runtimeURL)

    let info = try inspector.inspectApk(at: apkURL)

    #expect(
      info
        == ApkPackageInfo(
          packageName: "com.example.demo",
          versionCode: 42,
          versionName: "1.2.3",
          abis: ["arm64-v8a", "x86_64"],
          permissions: ["android.permission.INTERNET", "android.permission.CAMERA"]
        ))
  }

  @Test
  func decodesNullOptionalValues() throws {
    let directory = try TemporaryDirectory()
    let apkURL = directory.url.appendingPathComponent("minimal.apk")
    let script = """
      #!/bin/sh
      printf '%s\\n' '{"ok":true,"data":{"packageName":"com.example.minimal","versionCode":null,"versionName":null,"abis":[],"permissions":[]}}'
      """
    let runtimeURL = try directory.writeExecutable("droidnest-runtime", script: script)
    let inspector = RustRuntimeInspector(runtimeURL: runtimeURL)

    let info = try inspector.inspectApk(at: apkURL)

    #expect(info.packageName == "com.example.minimal")
    #expect(info.versionCode == nil)
    #expect(info.versionName == nil)
    #expect(info.abis.isEmpty)
    #expect(info.permissions.isEmpty)
  }

  @Test
  func mapsErrorEnvelopeToRejectedCodeAndFriendlyMessage() throws {
    let directory = try TemporaryDirectory()
    let apkURL = directory.url.appendingPathComponent("broken.apk")
    let script = """
      #!/bin/sh
      printf '%s\\n' '{"ok":false,"error":{"code":"manifest_invalid","message":"internal detail"}}'
      exit 1
      """
    let runtimeURL = try directory.writeExecutable("droidnest-runtime", script: script)
    let inspector = RustRuntimeInspector(runtimeURL: runtimeURL)

    do {
      _ = try inspector.inspectApk(at: apkURL)
      Issue.record("expected manifest_invalid rejection")
    } catch let error as ApkInspectionError {
      #expect(error == .rejected(code: "manifest_invalid"))
      #expect(error.errorDescription == "AndroidManifest.xml 无法解析，安装包可能已损坏。")
    } catch {
      Issue.record("unexpected error: \(error)")
    }
  }

  @Test
  func mapsKnownAndUnknownRejectionCodesToStableMessages() {
    let expectations: [(String, String)] = [
      ("unsupported_package_kind", "目前只支持解析 APK 文件。"),
      ("package_not_found", "找不到所选安装包，它可能已被移动或删除。"),
      ("not_regular_file", "所选路径不是有效的 APK 文件。"),
      ("not_zip_archive", "无法读取安装包，文件可能已损坏。"),
      ("manifest_missing", "安装包中缺少 AndroidManifest.xml。"),
      ("manifest_too_large", "AndroidManifest.xml 过大，无法解析。"),
      ("manifest_unreadable", "无法读取安装包中的 AndroidManifest.xml。"),
      ("manifest_invalid", "AndroidManifest.xml 无法解析，安装包可能已损坏。"),
      ("package_name_missing", "AndroidManifest.xml 中没有声明包名。"),
      ("io_error", "读取安装包失败，请检查文件权限。"),
      ("some_future_code", "无法解析该安装包。"),
    ]

    for (code, message) in expectations {
      #expect(ApkInspectionError.rejected(code: code).errorDescription == message)
    }
  }

  @Test
  func treatsInvalidJsonAsInvalidResponseOrRuntimeFailure() throws {
    let directory = try TemporaryDirectory()
    let apkURL = directory.url.appendingPathComponent("sample.apk")

    let zeroExitURL = try directory.writeExecutable(
      "runtime-zero-exit",
      script: """
        #!/bin/sh
        printf 'not json'
        exit 0
        """
    )
    do {
      _ = try RustRuntimeInspector(runtimeURL: zeroExitURL).inspectApk(at: apkURL)
      Issue.record("expected invalidResponse")
    } catch let error as ApkInspectionError {
      #expect(error == .invalidResponse)
    }

    let failureExitURL = try directory.writeExecutable(
      "runtime-failure-exit",
      script: """
        #!/bin/sh
        printf 'not json'
        exit 3
        """
    )
    do {
      _ = try RustRuntimeInspector(runtimeURL: failureExitURL).inspectApk(at: apkURL)
      Issue.record("expected runtimeFailed")
    } catch let error as ApkInspectionError {
      #expect(error == .runtimeFailed)
    }
  }

  @Test
  func rejectsSuccessEnvelopeWithNonZeroExitOrMissingData() throws {
    let directory = try TemporaryDirectory()
    let apkURL = directory.url.appendingPathComponent("sample.apk")

    let nonzeroURL = try directory.writeExecutable(
      "runtime-nonzero-success",
      script: """
        #!/bin/sh
        printf '%s\\n' '{"ok":true,"data":{"packageName":"com.example.demo","versionCode":1,"versionName":"1.0","abis":[],"permissions":[]}}'
        exit 1
        """
    )
    do {
      _ = try RustRuntimeInspector(runtimeURL: nonzeroURL).inspectApk(at: apkURL)
      Issue.record("expected invalidResponse")
    } catch let error as ApkInspectionError {
      #expect(error == .invalidResponse)
    }

    let missingDataURL = try directory.writeExecutable(
      "runtime-missing-data",
      script: """
        #!/bin/sh
        printf '%s\\n' '{"ok":true}'
        exit 0
        """
    )
    do {
      _ = try RustRuntimeInspector(runtimeURL: missingDataURL).inspectApk(at: apkURL)
      Issue.record("expected invalidResponse")
    } catch let error as ApkInspectionError {
      #expect(error == .invalidResponse)
    }
  }

  @Test
  func reportsRuntimeUnavailableWhenExecutableCannotBeLaunched() throws {
    let directory = try TemporaryDirectory()
    let missingRuntimeURL = directory.url.appendingPathComponent("missing-runtime")
    let apkURL = directory.url.appendingPathComponent("sample.apk")
    let inspector = RustRuntimeInspector(runtimeURL: missingRuntimeURL)

    do {
      _ = try inspector.inspectApk(at: apkURL)
      Issue.record("expected runtimeUnavailable")
    } catch let error as ApkInspectionError {
      #expect(error == .runtimeUnavailable)
      #expect(error.errorDescription == "APK 解析组件不可用，请重新构建应用。")
    }
  }
}
