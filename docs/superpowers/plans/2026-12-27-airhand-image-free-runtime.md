# DroidNest 无系统镜像运行 Airhand Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 原版 Airhand 1.0.3 经 Finder 打开、安装并在独立 Mac 窗口里启动，可操作真实界面，重启可复用，联网会话单独验收。

**Architecture:** 保留 Swift 安装器、窗口和 Rust 检查器。每个获准的 APK 由一个独立的 JVM 工作进程持有 Android 对象、消息循环、图形和原生库上下文。通过已有 session 协议扩展传递帧和输入。Rust 小型解释器继续服务原来的受控样例。

**Tech Stack:** macOS 14+，Swift 6，Rust 1.88+，JDK 21，Gradle 8.11.1，unidbg 0.9.9，dex2jar，Robolectric，ASM。

**Spec:** [架构](../../architecture.md)、[运行时协议](../../runtime-protocol.md)、[验收基线](../../compatibility-matrix.md) 和用户要求的双击原包、无 Android 镜像。

## 本机验收进度

| 环节 | 实测结果 |
| --- | --- |
| 方案评审 | 两名子代理审核施工计划。后续两名子代理复核引擎和桌面代码，另有专人复核会话密钥及原生调用关闭路径。 |
| 原生与框架 | `8be12aa`、`93a9ff4`。原版 APK 和安装副本摘要一致。4,287 个类、18,225 个原始方法通过清单比对。原包 Application 执行 JNI 初始化，两个 Provider 已启动。 |
| 交互 | `9ca42e2`、`1f34fec`。原始登录页、空表单校验、数字键、语言菜单、返回和切换英文都已通过。 |
| 桌面 | `a150116`。实际在 Finder 双击冷启动、重开保留当前窗口、重启沿用安装 ID、关闭回收。保留原有无关应用。 |
| 业务依赖 | `2f1dbac` 起验证原库控制器断开路径、会话密钥和单次联网授权。详见[实测矩阵](../../compatibility-matrix.md)。 |
| 2026-12-28 | 原包登录请求已在离线测试中独立验签，挑战接口单独实测返回 HTTP 200。控制器两轮启停均收到连接中和断开事件。后续已接入受限中继，原版控制器通过固定证书校验并收到真实服务要求认证的响应。使用真实挑战的离线表单签名及合成 H.264 画面验证通过。 |
| 待验收 | 授权测试账号、真实登录、带令牌的中继注册、远端媒体流、双向控制、断线重连。没有短信或设备授权，不执行这些外部操作。 |

本机专用包在用户 Applications 下。已关联 APK，系统没有安装 Android 镜像。项目没有发布含有第三方二进制的安装包。旧计划中单独跳过 Application 的 Activity 结果不可用作验收。

## Global Constraints

- 固定只读 Airhand APK 的 SHA-256 为 `22322606040d817a3f4ac85c3e0d132f8dcd307e375fe67d65630e6bfbba6b6c`，包名 `app.likedesk.pro.test`，launcher 为 `app.airhand.android.ui.MainActivity`。测试输入由 `DROIDNEST_AIRHAND_APK` 提供。禁止改包、重签、重编应用源代码、跳过 Application、硬编码画面或给 JNI 伪造返回值。
- 不启动 Android OS、AVD、虚拟机或 Play 服务。允许使用独立 Android 框架 JAR、用户态原生库、JVM 和指令翻译。禁止将 APK 的 .so 交给 macOS 动态加载器。默认禁止联网及访问个人数据。真实登录和远控须有授权的测试账号、测试设备与隔离网络。
- 在可分发沙箱完成前，仅允许开发构建对经哈希固定的原包启用实验引擎。包名不构成信任。使用隔离副本，验证将被实际执行的字节。任意 APK 不得经 JVM 暴露宿主 Java API。缺少能力须明确失败，不自动回退并重放初始化。
- 沿用 MITNC-1.0，第三方各自遵循原许可。仅开发时解析依赖，离线运行。产品打包前逐一核对 JRE、传递依赖、原生后端和 Android 资源的许可与通知。禁止提交二进制、密钥、原包、构建缓存和私有日志。
- 在当前开发分支逐节提交并推送。每次执行限定临时目录、资源与子进程，结束销毁。保留原 APK、现有缓存、用户目录、旧版本。失败测试与成功验收分开统计。

## Review Focus

- 原包真实 JNI 必须命中导出函数并正常返回，原生异常、未解析符号、超时和进程崩溃必须阻断启动。
- DEX 转换丢失代码、缺资源、未注册 Provider、错误类加载器或启动了替代 Application 都会使首屏证据无效。
- 处理后端拒绝、输入路径替换、帧过大、跨会话输入和提前 EOF，不能污染旧版本。
- 启动画面、诊断页、空白帧、仅生命周期成功不计正常运行。需要实际点击、内容变化、返回及重启。
- macOS 文件关联与运行时分别验收。显式 open -a 和直接回调只证明局部链路。不要擅自覆盖现有默认程序。

---

## 引擎取舍和退出条件

| 候选 | 验证理由 | 失败后行动 |
| --- | --- | --- |
| [unidbg](https://github.com/zhkl0228/unidbg) | 复用 ARM64 用户态、ELF 装载、JNI、Android 依赖解析。先用软件后端，不请求虚拟化权限 | 若某个 Android API 版本缺符号，按实际依赖补齐可验证的系统行为。不能因调用返回零判定成功 |
| [dex2jar](https://github.com/ThexXTURBOXx/dex2jar) + [Robolectric](https://robolectric.org/architecture/) | 在同一 JVM 中复用 Android Framework 实现和原包 Compose 代码。APK 仅作为资源及字节码输入。转换结果仅在沙箱使用 | 捕获转换、校验、资源和渲染错误。对照原始 DEX 修复转换或更换转换器。禁止关闭字节码验证 |
| Rust 限定解释器 | 保留已有轻量应用和只读检查功能 | 不能承载完整 Android 框架时维持明确诊断，不继续按 Airhand 混淆名称补指令 |

## 双人审核后的强制验收补充

- Task 1 至 3 的 Gradle 任务仅编译和收集依赖。下文所有涉及 APK 的 Java 测试改由 Task 0 的受限 JVM 离线执行。前置第三方版本锁、来源和可再分发审查。未完成再分发核验的组件仅限本机开发。
- Task 1 核验真实导出入口、正常返回 PC、init 内的日志副作用和未处理异常。独立的协议版本 10 无法代替 init 证据。
- Task 2 核对原 DEX 和转换后的类、方法描述符、转换异常及占位代码，开启 JVM 校验，记录执行类来源。核验同一次 onCreate → init → guest → onCreate 返回。区分静态和实例接收者，对不支持的对象身份和 JNI 回调显式报错。
- Task 6 的诊断页、空布局、空帧反例提前到首次报告首屏之前。独立 JVM 离线绘制并能交互后再接入宿主。
- Swift → Rust → JVM 分层监督。控制行上限 1 MiB，按 requestId 关联输入，图像独立传输或限长分片。每窗口最多一个未消费帧。
- Task 5 正式交付前嵌入受信 JRE、签名 helper、锁定的引擎和离线依赖。正式包忽略环境变量和工作目录回退。无开发环境断网冷启，移除开发入口。必须实测 Finder 冷启动双击、重复双击复用、重启和失败回滚。

### Task 0: 先隔离再执行

**Files:** `engine/run.py`、`engine/worker.sb`、`engine/test_runner.py`、`engine/src/test/java/dev/droidnest/engine/IsolationTest.java`。

**Interfaces:** 开发监督器限定只读输入、固定摘要、独立工作区、堆限制、进程组及超时。生产监督器在 Task 4 移入 Rust。开发阶段使用 macOS sandbox-exec 默认拒绝并明确许可系统、JRE、受信引擎和私有工作目录。隔离失败直接拒绝。

- [x] 运行 `python3 -B engine/test_runner.py`，证明文件读写、联网、进程创建、输入替换与超时的拒绝测试需要隔离。
- [x] 完成开发隔离，运行 Java 探针实测允许和拒绝的操作，确认工作目录销毁。提交「引擎：隔离本机验证进程并限制输入」。

### Task 1: 原版 ARM64 库独立验收

**Files:** 新建 `engine/settings.gradle`、`engine/build.gradle`、`engine/src/main/java/dev/droidnest/engine/NativeEngine.java` 和 `engine/src/test/java/dev/droidnest/engine/NativeEngineTest.java`。

**Interfaces:** `NativeEngine(Path apk)` 属于一个会话，`load(String library)` 在 guest 内解析依赖和初始化，`invoke(String owner, String name, String descriptor, Object[] args)` 传递真实参数。关闭释放 guest。

- [x] 用原库写红测。检查 `init(Ljava/lang/String;)V` 执行到正常返回并有可观测的运行证据，`protocolVersion()I` 读取真实返回值。错误符号、错误输入及超时必须失败。
- [x] 运行 `python3 -B engine/run.py engine/build/engine native "$DROIDNEST_AIRHAND_APK"`，确认缺引擎时失败。固定依赖，限制读取量、路径、CPU 时间与文件系统。拒绝未支持的 JNI 签名。
- [x] 重新运行并比对 ELF 导出、依赖、真实调用结果。单独报告原生成功，尚不计应用成功。提交「引擎：执行原版 ARM64 JNI 并核验调用结果」。

### Task 2: Android 框架和原包 DEX

**Files:** `engine/src/main/java/dev/droidnest/engine/{ApkClasses,AndroidSession,GuestBridge}.java`、`engine/src/test/java/dev/droidnest/engine/AndroidSessionTest.java`、`engine/build.gradle`。

**Interfaces:** `AndroidSession.start(Path apk, String application, String launcher)` 校验身份、装载 APK 资源、真实 Application 和启动 Activity。框架通过明确的桥接类绑定 System.loadLibrary 与 native 方法至 Task 1。Java 对象和 JNI 实例只在同一个会话复用。

- [ ] 写红测并运行 `python3 -B engine/run.py engine/build/engine android "$DROIDNEST_AIRHAND_APK"`。要求原 Application.onCreate 返回、真实 JNI 计数、正确 Activity 实例以及 APK 资源文本。覆盖损坏 DEX、错误签名和异常传播。
- [x] 读取 classes*.dex，在私有目录转换并验证，处理合法的 DEX/JVM 差异。使用 Robolectric 的二进制 APK 资源和 Android 运行环境。执行注册的内容提供器、Application、Activity 和 Looper，追踪实际重定向。
- [x] 复跑原包，核对异常链和初始化顺序。无可用引擎时原 Rust 诊断保持通过。提交「引擎：启动原包 Application 和 Activity」。

### Task 3: 原生绘制与交互

**Files:** `engine/src/main/java/dev/droidnest/engine/{FramePump,SessionMain}.java`、`engine/src/test/java/dev/droidnest/engine/FramePumpTest.java`、`docs/runtime-protocol.md`。

**Interfaces:** 远端帧带会话内递增序号、像素宽高和有界 PNG。输入映射到 Android MotionEvent 和 KeyEvent，帧按需刷新。

- [x] 增加首帧及点击测试。在 `engine/run.py` 的 `frames` 模式中确认仅空白或启动图无法通过。
- [ ] 在 Android 主线程推进消息、布局、Choreographer 和真实 draw，读取应用的可访问性节点辅助验收。先验证手机布局，TV 路径分开记录。限制图像、输入速率与缓冲数量。
- [x] 离线验证未登录首页、打开设置或切换页面、返回、文字输入、重启。截图仅临时目视复核。提交「渲染：传输真实应用帧并回送交互」。

### Task 4: 会话隔离与宿主接入

**Files:** `runtime/src/{main,protocol}.rs`、`runtime/src/engine.rs`、`macOS/Sources/DroidNestCore/RustRuntimeSession.swift`、`macOS/Sources/DroidNest/ActivityWindowView.swift`、`scripts/verify-real-apk.sh`，对应 Rust 和 Swift 测试。

**Interfaces:** 检查阶段保持只读。session 启动前选择一次后端。每个安装副本、引擎进程和窗口一一对应。仅经校验的首帧允许自动更新提交。

- [x] 加入真实文件哈希不匹配、超时、断流、恶意尺寸、丢帧、关闭和双窗口测试。运行 `cargo test --locked --manifest-path runtime/Cargo.toml` 和 `swift test --package-path macOS` 看红测。
- [x] 宿主监督进程和超时，限制权限与临时目录，输入按窗口缩放，过滤诊断和无效帧，接入停止和回收。失败保持旧安装。无安全隔离时禁用通用 JVM 路径。
- [ ] 验证原版及四个样例，独立验证一款未适配 APK 的拒绝路径。提交「会话：隔离运行引擎并接入独立窗口」。

### Task 5: Finder 及离线包

**Files:** `scripts/package-macos-app.sh`、`macOS/Resources/Info.plist`、`macOS/Sources/DroidNest/{DroidNestAppDelegate,AppModel}.swift`、`macOS/Tests/DroidNestCoreTests/`、`docs/compatibility-matrix.md`。

**Interfaces:** 检查实际默认处理程序，用户主动设置后验证。运行依赖只来自可信安装内容，宿主不依赖开发环境 PATH。

- [ ] 写测试，检查打包缺少 helper、后端、许可、启动失败、重复打开及更新回滚。
- [ ] 在临时目录构建本机开发包，验证离线启动、文件打开、菜单栏、Dock、关窗、重启和卸载。保留已有默认应用，实测默认双击须经系统交互。
- [x] 仅用户真实需要的安装结果留在正式位置。测试关联还原，记录实测和未测项。提交「宿主：打包离线运行组件并验证文件打开」。

### Task 6: 正常运行的验收边界

**Files:** `scripts/verify-real-apk.sh`、`scripts/test_verify_real_apk.py`、`docs/compatibility-matrix.md`、`README.md`。

- [x] 红测区分 inspect、原生调用、Application、首屏、可交互、Finder、在线业务。缺证据不能提升等级。用 `python3 -B scripts/test_verify_real_apk.py` 核对。
- [ ] 独立验证存储持久化、键盘、窗口缩放、CPU/内存、离线诊断。按功能开放受控联网、账号登录和连接，在获授权的设备验证双向操作、断线与退出。未验证在线业务不得宣称全面正常运行。
- [x] 执行全量 Rust fmt、Clippy、test、release，Swift test/build，Java 测试、打包和 `scripts/verify-real-apk.sh "$DROIDNEST_AIRHAND_APK"`。复核 SHA-256，记录 ABI、入口、首次故障和首帧证据。
- [ ] 独立子代理复审差异，修复重要问题，重新执行验收，更新矩阵，提交并核对远端 HEAD。清理本次所有测试资源。
