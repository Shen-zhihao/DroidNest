<p align="center">
  <img src="brand/github/banner.png" alt="DroidNest" width="800">
</p>

<p align="center">
  <strong>在独立的 macOS 窗口中打开受支持的 Android APK</strong><br>
  适用于 Apple Silicon · 无需安装 Android 系统镜像或配置 AVD
</p>

<p align="center">
  <a href="README.md">English</a> ·
  <a href="#快速开始">快速开始</a> ·
  <a href="docs/compatibility-matrix.md">兼容性实测</a> ·
  <a href="docs/roadmap.md">开发路线</a> ·
  <a href="LICENSE">MITNC-1.0</a>
</p>

<p align="center">
  <a href="https://github.com/Shen-zhihao/DroidNest/actions/workflows/ci.yml"><img src="https://github.com/Shen-zhihao/DroidNest/actions/workflows/ci.yml/badge.svg?branch=main" alt="主分支持续集成"></a>
</p>

DroidNest 是一个实验性的 Android 应用兼容层。把可信的 APK 拖进 DroidNest，或在访达中双击打开，受支持的应用就会在独立、可缩放的 Mac 窗口中运行。你可以从菜单栏重新打开已安装的应用。再次双击同一个 APK 会回到正在运行的窗口。

**目前兼容范围有限。** 已验证四个示例应用和一个原版 Airhand 构建的登录页。通用 APK 兼容、真实账号登录和远程控制仍在开发中。

## 快速开始

在 Apple Silicon Mac 上准备 macOS 14 或更高版本、Xcode 16 或更高版本（Swift 6）、Rust 1.88 或更高版本及 Cargo、包含 `jlink` 的 JDK 21 和 Gradle 8.11.1。首次构建需要联网下载依赖。

```sh
git clone https://github.com/Shen-zhihao/DroidNest.git
cd DroidNest
./build.sh
```

已有源码时，在项目根目录执行 **`./build.sh`** 即可。脚本将带完整本地运行引擎的 **`DroidNest.dmg`** 放在项目根目录，校验成功后才替换上一次的安装包。它会打印文件路径，安装由你手动完成。

1. 打开 `DroidNest.dmg`，把 **DroidNest** 拖到 **应用程序**。
2. 启动 DroidNest，将单个 `.apk` 文件拖入主窗口，应用会自动导入并尝试启动。
3. 如果希望在访达中双击打开 APK，选择菜单栏的 **DroidNest → 设为 APK 默认打开方式…**。此设置对所有 `.apk` 文件生效。

安装包内置了精简的 Java 运行环境。打包脚本会先在 Gradle Wrapper 缓存中查找 8.11.1，再从 `PATH` 查找。也可以用 `GRADLE` 指定可执行文件路径。

## 已验证的功能

| APK | 运行方式 | 实测结果 |
| --- | --- | --- |
| [Java Views](samples/views/) | Rust | 点击按钮后，标题和按钮文字同步更新 |
| [Kotlin Compose](samples/compose/) | Rust | Material 3 按钮、`remember` 状态和条件内容 |
| [JNI 计数器](samples/jni/) | Rust | 两个按钮通过 ARM64 原生代码更新计数 |
| [JNI 字符串](samples/strings/) | Rust | 显示 Unicode 文本，验证 UTF-16 和修改版 UTF-8 的长度 |
| Airhand 1.0.3 | 完整本地引擎 | 访达双击启动、原版 Compose 登录页、数字输入、语言切换、离线登录请求验签和控制器启停 |

完整版本仍使用 Rust 路径处理其他 APK。只有 SHA-256 与[已验证的 Airhand 原包](docs/compatibility-matrix.md)一致时，才会启用独立的 JVM 进程。同版本号的其他构建也可能无法运行。目前不支持分包、Google Play 服务或 Play 商店。

**数据与联网。** 请只打开可信的 APK。安装副本和应用目录保存在 `~/Library/Application Support/DroidNest/`。Airhand 默认离线，在窗口工具栏选择「仅 HTTPS」可放行 TCP 443。选择「受限中继」会额外允许原包指定的单个 UDP 4433 中继。切换需要确认重启，当前输入会清空。原版控制器已抵达真实中继的身份认证环节，账号登录和远程桌面仍待验收。关窗后会话密钥和偏好设置会被清除。请仅使用专用测试账号。

## 用示例验证

安装 Android SDK Platform 35，并确保可以从命令行运行 Gradle。在项目根目录构建 [Java Views 示例](samples/views/)。

```sh
gradle --no-daemon -p samples/views assembleDebug
./scripts/verify-real-apk.sh samples/views/build/outputs/apk/debug/views-debug.apk
```

报告中应出现 `"viewKind": "rendered"` 和 `"lifecycleComplete": true`。用 DroidNest 打开同一个 APK，点击 **Continue**，标题应变成 **Ready**，按钮应变成 **Back**。

## 参与开发

[SwiftUI 和 AppKit 宿主](macOS/)负责窗口、文件关联和输入。[Rust 运行时](runtime/README.md)负责读取 APK、解释受支持的 DEX 指令及管理会话。[可选引擎](engine/README.md)组合使用 dex2jar、Robolectric 和 unidbg，在独立进程中执行已核验的应用代码，并通过软件翻译 ARM64 指令。

只开发轻量版时，无需 JDK 和 Gradle。在项目根目录执行以下命令。

```sh
cargo test --locked --manifest-path runtime/Cargo.toml
cargo build --release --locked --manifest-path runtime/Cargo.toml
swift test --package-path macOS
swift run --package-path macOS DroidNest
```

轻量版打包命令为 `./scripts/package-macos-app.sh`，输出到 `dist/DroidNest.app`。如果目标已存在，脚本会停止以免覆盖。

[架构](docs/architecture.md) · [运行时协议](docs/runtime-protocol.md) · [贡献指南](CONTRIBUTING.md) · [安全反馈](SECURITY.md) · [Agent 指南](AGENTS.md) · [llms.txt](llms.txt) · [品牌资源](brand/README.md)

## 许可证

DroidNest 采用自定义的 [MIT + NO CLAUDE 许可证（MITNC-1.0）](LICENSE)，源码公开可读。第 2 条排除了 Anthropic、Claude、Claude Code 及其他指定主体。该许可证与标准 MIT 有区别，未获 OSI 认证。第三方组件保留各自许可。完整引擎安装包目前仅供本地开发，再分发仍需核对第三方许可。
