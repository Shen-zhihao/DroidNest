import Foundation

public enum ApkInspectionError: LocalizedError, Equatable, Sendable {
  case runtimeUnavailable
  case runtimeFailed
  case invalidResponse
  case rejected(code: String)

  public var errorDescription: String? {
    switch self {
    case .runtimeUnavailable:
      return "APK 解析组件不可用，请重新构建应用。"
    case .runtimeFailed:
      return "APK 解析组件运行失败。"
    case .invalidResponse:
      return "APK 解析结果格式无效。"
    case .rejected(let code):
      switch code {
      case "unsupported_package_kind":
        return "目前只支持解析 APK 文件。"
      case "package_not_found":
        return "找不到所选安装包，它可能已被移动或删除。"
      case "not_regular_file":
        return "所选路径不是有效的 APK 文件。"
      case "not_zip_archive":
        return "无法读取安装包，文件可能已损坏。"
      case "manifest_missing":
        return "安装包中缺少 AndroidManifest.xml。"
      case "manifest_too_large":
        return "AndroidManifest.xml 过大，无法解析。"
      case "manifest_unreadable":
        return "无法读取安装包中的 AndroidManifest.xml。"
      case "manifest_invalid":
        return "AndroidManifest.xml 无法解析，安装包可能已损坏。"
      case "package_name_missing":
        return "AndroidManifest.xml 中没有声明包名。"
      case "io_error":
        return "读取安装包失败，请检查文件权限。"
      default:
        return "无法解析该安装包。"
      }
    }
  }
}

public struct RustRuntimeInspector: ApkPackageInspecting, Sendable {
  public typealias RuntimeResolver = @Sendable () -> URL?

  private let resolveRuntime: RuntimeResolver

  public init(runtimeURL: URL) {
    self.resolveRuntime = { runtimeURL }
  }

  public init(locator: RuntimeExecutableLocator = RuntimeExecutableLocator()) {
    self.resolveRuntime = { locator.locate() }
  }

  public func inspectApk(at url: URL) throws -> ApkPackageInfo {
    guard let runtimeURL = resolveRuntime() else {
      throw ApkInspectionError.runtimeUnavailable
    }

    let result = try runRuntime(executableURL: runtimeURL, apkURL: url)
    let envelope: RuntimeResponseEnvelope
    do {
      envelope = try JSONDecoder().decode(RuntimeResponseEnvelope.self, from: result.standardOutput)
    } catch {
      throw result.terminationStatus == 0
        ? ApkInspectionError.invalidResponse
        : ApkInspectionError.runtimeFailed
    }

    if envelope.ok {
      guard result.terminationStatus == 0,
        let packageInfo = envelope.data,
        packageInfo.packageName.isEmpty == false
      else {
        throw ApkInspectionError.invalidResponse
      }
      return packageInfo
    }

    throw ApkInspectionError.rejected(code: envelope.error?.code ?? "unknown")
  }
}

private struct RuntimeResponseEnvelope: Decodable {
  let ok: Bool
  let data: ApkPackageInfo?
  let error: RuntimeErrorEnvelope?
}

private struct RuntimeErrorEnvelope: Decodable {
  let code: String
  let message: String?
}

private struct RuntimeProcessResult: Sendable {
  let terminationStatus: Int32
  let standardOutput: Data
}

private func runRuntime(executableURL: URL, apkURL: URL) throws -> RuntimeProcessResult {
  let fileManager = FileManager.default
  let outputURL = fileManager.temporaryDirectory.appendingPathComponent(
    "droidnest-runtime-\(UUID().uuidString).stdout")
  guard fileManager.createFile(atPath: outputURL.path, contents: nil) else {
    throw ApkInspectionError.runtimeFailed
  }
  defer {
    try? fileManager.removeItem(at: outputURL)
  }

  let process = Process()
  process.executableURL = executableURL
  process.arguments = ["inspect", apkURL.path]
  process.standardInput = FileHandle.nullDevice
  process.standardError = FileHandle.nullDevice

  do {
    let outputHandle = try FileHandle(forWritingTo: outputURL)
    defer {
      try? outputHandle.close()
    }
    process.standardOutput = outputHandle
    do {
      try process.run()
    } catch {
      throw ApkInspectionError.runtimeUnavailable
    }
    process.waitUntilExit()
  } catch let error as ApkInspectionError {
    throw error
  } catch {
    throw ApkInspectionError.runtimeFailed
  }

  let standardOutput = (try? Data(contentsOf: outputURL)) ?? Data()
  return RuntimeProcessResult(
    terminationStatus: process.terminationStatus,
    standardOutput: standardOutput
  )
}
