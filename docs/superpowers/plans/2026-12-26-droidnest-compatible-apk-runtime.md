# DroidNest Compatible APK Runtime Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 让已安装的 APK 从 Finder、Dock、拖放或菜单栏进入 DroidNest 的持久化安装目录，并在不依赖 Android 系统镜像的前提下，通过逐步扩展的 DEX、Android Framework 和 Jetpack Compose 桥接，在独立可调整大小的 macOS 窗口中显示真实应用界面或清晰的兼容性诊断。

**Architecture:** SwiftUI/AppKit 负责 Launch Services、拖放、菜单栏、持久化安装目录、每个 APK 的独立窗口和输入分发。Rust 负责 APK、AXML、DEX、资源表、生命周期和受限 Framework/Compose 适配。两端通过现有 JSON session 协议交换就绪、Activity 生命周期、View 树、诊断和输入事件，不使用 Android 系统镜像或完整虚拟机。

**Tech Stack:** Swift 6、SwiftUI、AppKit、Foundation、Rust 1.88+、Cargo、Serde、ZIP/AXML/DEX 解析、MITNC-1.0。

**Spec:** `docs/roadmap.md`、`docs/runtime-protocol.md`、`AGENTS.md` 以及本次需求“直接打开任意 APK、持久化安装、菜单栏/Dock 交互、无需 Android 镜像”。

## Global Constraints

- APK 导入必须复制到 `~/Library/Application Support/DroidNest/Imports/`，原始文件保持不变。
- Finder 打开、拖入窗口、菜单栏选择和主窗口导入必须复用同一导入流程与持久化目录。
- 不引入 Android 系统镜像、Play Store、Google Play Services 或完整 Android VM。
- 不把 unsupported opcode、缺少资源、未实现 Framework 或 Compose 解释成真实渲染成功。
- 所有真实 APK 验证只读使用外部 APK，验证产生的复制文件、catalog、构建目录、进程和报告按归属清理。
- 每个关键节点都要完成格式检查、lint、类型检查、必要测试、构建、自审 diff 后提交。
- 当前共享工作区已有提交 `f528d03`、`9f4edaf`、`0c3b102`，后续只在当前分支追加提交，不重置或覆盖已有改动。
- 许可证继续使用根目录 MITNC-1.0，第三方代码与 APK 仍按其原始许可处理。

## Review Focus

- **文件打开一致性**。双击、拖放、菜单栏和主窗口导入必须生成同一份安装记录，测试归属为 Task 1。
- **安装状态恢复**。catalog 损坏、源文件被删除、重复导入和半完成导入必须可恢复，测试归属为 Task 1。
- **Activity 重定向**。`Intent`、`startActivity`、`finish` 和最多四层跳转必须保持生命周期和窗口状态一致，测试归属为 Task 2。
- **真实 DEX 边界**。direct/virtual method 分组、35c/3rc invoke、宽寄存器、无效跳转和未知方法不得越界或假成功，测试归属为 Task 3。
- **真实 UI 结果**。标准 View、资源布局和 Compose 路径必须分别记录真实渲染、降级诊断或明确失败，测试归属为 Task 5、Task 6 和 Task 8。

## Current Baseline

- [x] `f528d03` 已打通 APK 导入、runtime 协议、最小 DEX、Activity 生命周期、macOS Activity 窗口和基础安装目录。
- [x] `9f4edaf` 已加入标准 View 初步桥接、Activity 重定向基础和运行时兼容诊断。
- [x] `0c3b102` 已修正 DEX 35c invoke 编码并让 Airhand 从 launcher Activity 重定向到 `TvActivity`。
- [x] 当前本地验证包含 Rust 33 个测试、Swift 26 个测试、clippy、Swift build 和 Airhand session。
- [x] Airhand 当前可进入 `ready → created → view → started → resumed`，View 内容仍是 Compose 兼容性诊断。

## Acceptance Target

完成计划后，以下行为必须可验证。

1. 打包的 `DroidNest.app` 注册 `.apk` 文件类型。双击 APK、拖入主窗口或从菜单栏选择都会导入到 Application Support 并恢复安装记录。
2. 每个已安装 APK 可以从菜单栏、主窗口和 Dock 打开自己的窗口。已支持的路径渲染基础界面，未支持的路径显示兼容性报告。
3. 传统 Android View APK 能经过 Manifest、DEX、资源表、布局和标准控件桥接，至少显示 Text、Button、Image、LinearLayout、FrameLayout 和 ScrollView。
4. Jetpack Compose APK 能完成 `ComposeView`/`setContent` 的最小宿主桥接。可识别的基础 Text、Column、Row、Button 节点转成 DroidNest View 树。复杂 Modifier、动画和资源缺口显示诊断。
5. 任何 malformed APK 或 unsupported runtime path 都不会导致宿主崩溃、假成功或遗留临时资源。
6. 真实 APK 兼容性矩阵记录至少一个标准 View APK、Airhand Compose APK、一个缺少 `classes.dex` 的 APK 和一个 malformed APK。

### Task 1: Finish the installed-app host experience

**Files:**
- Create: `macOS/Sources/DroidNestCore/ApkArtifactStore.swift` is already present and becomes the catalog contract.
- Modify: `macOS/Sources/DroidNest/AppModel.swift`
- Modify: `macOS/Sources/DroidNest/ContentView.swift`
- Modify: `macOS/Sources/DroidNest/DroidNestApp.swift`
- Modify: `macOS/Sources/DroidNest/DroidNestAppDelegate.swift`
- Modify: `macOS/Sources/DroidNest/MenuBarContentView.swift`
- Modify: `macOS/Resources/Info.plist`
- Modify: `scripts/package-macos-app.sh`
- Test: `macOS/Tests/DroidNestCoreTests/ApkArtifactStoreTests.swift`

**Interfaces:**
- `ApkArtifactStore.load() throws -> [ApkArtifact]`
- `ApkArtifactStore.save(_ artifacts: [ApkArtifact]) throws`
- `DroidNestAppDelegate.application(_:open:)` routes URLs to `AppModel.importPackages(from:)`.
- `AppModel.openArtifact(_ artifact: ApkArtifact)` selects and starts the installed artifact.

- [x] Verify the current catalog, file association, menu bar, and package script behavior against the existing tests and the existing reusable fixture.
- [x] Add an explicit drag-and-drop test seam in `ContentView` so multiple dropped URLs are collected before one import batch begins.
- [x] Add duplicate detection by `packageName` plus source digest in the installer. Re-importing the same APK updates the installed copy without creating an unbounded catalog entry.
- [x] Add a remove-installed-app action that stops its session, deletes only its own copied APK and catalog entry, and leaves unrelated files untouched.
- [x] Add `WindowGroup(for: ApkArtifact.ID.self)` or an equivalent coordinator so each installed artifact has an independent Activity window identity.
- [x] Verify the package script with a temporary `.app`, `plutil`, helper existence, `open -a <app> <apk>`, and a persisted catalog check.
- [ ] Commit with `宿主：完成安装入口与独立应用窗口`.

### Task 2: Make Activity redirects first-class

**Files:**
- Modify: `runtime/src/interpreter.rs`
- Modify: `runtime/src/activity.rs`
- Modify: `runtime/src/main.rs`
- Modify: `runtime/src/protocol.rs`
- Modify: `macOS/Sources/DroidNestCore/RustRuntimeSession.swift`
- Test: `runtime/tests/activity.rs`
- Test: `runtime/tests/cli.rs`

**Interfaces:**
- `ActivityExecution { root_view: BasicView, executed_instructions: u32, next_activity_class: Option<String> }`
- `ActivityLifecycle::set_class_name(&mut self, class_name: impl Into<String>)`
- Session `ready` remains package-scoped. Activity events use the currently active class name.

- [x] Preserve the current bounded redirect behavior from `MainActivity` to `TvActivity`.
- [x] Add an explicit redirect chain test with two synthetic classes, one `Intent` constructor, one `startActivity`, and one `finish`.
- [ ] Add loop detection and a hard maximum of four redirects with `activity_redirect_limit` and `activity_redirect_loop` errors.
- [x] Ensure redirect failure leaves the parent Activity diagnostic window available and does not terminate the runtime helper unexpectedly.
- [x] Verify Airhand reports the target Activity class in lifecycle events and that shutdown destroys the active target.
- [ ] Commit with `runtime：稳定 Activity 重定向生命周期`.

### Task 3: Expand the bounded DEX execution core

**Files:**
- Modify: `runtime/src/interpreter.rs`
- Modify: `runtime/src/dex.rs`
- Modify: `runtime/src/protocol.rs`
- Test: `runtime/tests/dex.rs`
- Test: `runtime/tests/activity.rs`
- Test: `runtime/tests/cli.rs`

**Interfaces:**
- `DexFile::method_reference(method_index: u32) -> Option<&DexMethodReference>`
- `interpret_activity_on_create(dex: &DexFile, activity_class_name: &str) -> Result<ActivityExecution, InterpreterError>`
- `RuntimeSessionEvent::failure(code, message)` remains the stable error envelope.

- [ ] Add explicit `DexMethodReference` prototype return and parameter metadata so `move-result`, object result, integer result, and void calls can be distinguished.
- [x] Add tests for 35c and 3rc invoke encoding with one, two, five, and wide register indexes.
- [ ] Add bounded execution steps, branch target validation, and a stable `execution_limit` error.
- [ ] Add `move-result` integer handling, `move-wide`, `iget*`, `sput*`, `iput*`, arithmetic constants, and null checks needed by common Activity bootstrap code.
- [ ] Keep unknown external methods as explicit placeholders only when their return type is known. Return `unsupported_method` when the result shape cannot be preserved.
- [x] Run Airhand after each opcode group and record the first new unsupported instruction in the compatibility matrix.
- [ ] Commit with `runtime：扩展常用 DEX 执行指令`.

### Task 4: Add Android resources and traditional layout inflation

**Files:**
- Create: `runtime/src/resources.rs`
- Create: `runtime/src/layout.rs`
- Modify: `runtime/src/apk.rs`
- Modify: `runtime/src/view.rs`
- Modify: `runtime/src/interpreter.rs`
- Modify: `runtime/src/protocol.rs`
- Test: `runtime/tests/resources.rs`
- Test: `runtime/tests/layout.rs`

**Interfaces:**
- `ResourceTable::parse(data: &[u8]) -> Result<ResourceTable, ResourceError>`
- `ResourceTable::resolve_string(resource_id: u32) -> Option<&str>`
- `inflate_layout(resources: &ResourceTable, xml: &[u8]) -> Result<BasicView, LayoutError>`
- `BasicView` gains stable optional properties for text, orientation, padding, width, height, and resource identity.

- [x] Parse the minimal `resources.arsc` string pool, package table, resource IDs, and default string values without loading arbitrary resource code.
- [ ] Resolve `android:text`, `android:orientation`, `android:padding`, `android:layout_width`, and `android:layout_height` for the basic View set.
- [x] Inflate compiled binary XML layouts into Text, Button, Image, LinearLayout, FrameLayout, ScrollView, and Spacer nodes.
- [x] Map `setContentView(int layoutResId)` to the resource table and layout inflater.
- [x] Add malformed resource and missing resource tests that return stable diagnostics.
- [ ] Verify against a real traditional View APK before changing the Compose path.
- [ ] Commit with `runtime：接入资源表与基础布局膨胀`.

### Task 5: Build the minimum Compose host bridge

**Files:**
- Create: `runtime/src/compose.rs`
- Modify: `runtime/src/interpreter.rs`
- Modify: `runtime/src/view.rs`
- Modify: `runtime/src/protocol.rs`
- Modify: `macOS/Sources/DroidNestCore/RustRuntimeSession.swift`
- Modify: `macOS/Sources/DroidNest/ActivityWindowView.swift`
- Test: `runtime/tests/compose.rs`
- Test: `macOS/Tests/DroidNestCoreTests/RustRuntimeSessionTests.swift`

**Interfaces:**
- `ComposeBridge::new() -> ComposeBridge`
- `ComposeBridge::begin_content() -> ComposeNodeBuilder`
- `ComposeNodeBuilder::text(String)`, `column()`, `row()`, `button(String)`, and `finish() -> BasicView`
- Protocol `view` events continue to carry the same serializable View tree.

- [x] Detect `ComposeView`, `ComponentActivity.setContent`, and Compose runtime method families without treating arbitrary Compose internals as ordinary View methods.
- [x] Create a Compose host state that can return a diagnostic node with the exact unsupported method when a composable cannot be evaluated.
- [x] Bridge direct reachable primitives for Text, Column, Row, Button, Spacer, and basic padding/spacing modifiers.
- [x] Keep recomposition bounded to one initial composition pass. Do not add a full Composer or snapshot runtime in this task.
- [x] Render the resulting tree in the existing SwiftUI Activity window and show a Compose-specific compatibility status in the toolbar.
- [ ] Run Airhand again and require either a real basic Compose tree or a precise Compose diagnostic with the first unsupported runtime operation.
- [ ] Commit with `runtime：接入 Compose 最小 View 桥接`.

### Task 6: Add per-app windows and PD-like lifecycle controls

**Files:**
- Create: `macOS/Sources/DroidNestCore/RuntimeSessionCoordinator.swift`
- Modify: `macOS/Sources/DroidNest/AppModel.swift`
- Modify: `macOS/Sources/DroidNest/DroidNestApp.swift`
- Modify: `macOS/Sources/DroidNest/ActivityWindowView.swift`
- Modify: `macOS/Sources/DroidNest/MenuBarContentView.swift`
- Test: `macOS/Tests/DroidNestCoreTests/RuntimeSessionCoordinatorTests.swift`

**Interfaces:**
- `@MainActor final class RuntimeSessionCoordinator`
- `func start(for artifact: ApkArtifact) throws -> RustRuntimeSessionInfo`
- `func stop(for artifactID: ApkArtifact.ID)`
- `func isRunning(for artifactID: ApkArtifact.ID) -> Bool`
- `func view(for artifactID: ApkArtifact.ID) -> RuntimeViewNode?`

- [ ] Replace the single global runtime session with one coordinator entry per installed artifact.
- [ ] Open an independent resizable window per artifact ID and keep its title, Activity class, lifecycle state, and diagnostic status independent.
- [x] Make closing an Activity window stop only that APK session. Keep the menu bar and main catalog alive.
- [ ] Add menu bar actions for open, stop, reopen, remove, and reveal installed file.
- [x] Verify two installed fixture APKs can be opened independently without cross-updating their Views or lifecycle state.
- [ ] Commit with `宿主：支持多 APK 独立窗口与菜单栏控制`.

### Task 7: Add input and basic application services

**Files:**
- Create: `runtime/src/services.rs`
- Modify: `runtime/src/protocol.rs`
- Modify: `macOS/Sources/DroidNestCore/RustRuntimeSession.swift`
- Modify: `macOS/Sources/DroidNest/ActivityWindowView.swift`
- Test: `runtime/tests/services.rs`
- Test: `macOS/Tests/DroidNestCoreTests/RustRuntimeSessionTests.swift`

**Interfaces:**
- `RuntimeCommand::Input(InputEvent)` and `RuntimeCommand::Clipboard(ClipboardRequest)` in the JSON protocol.
- `BasicView` actions expose stable node IDs for button and text input events.
- `RuntimeServiceState` owns clipboard, app storage root, and viewport size.

- [ ] Add mouse click, key event, resize, and close events with request/response IDs.
- [ ] Add button action dispatch for the basic View model.
- [ ] Provide per-artifact storage under Application Support with path traversal checks.
- [ ] Add clipboard read/write through explicit host commands.
- [ ] Keep camera, Bluetooth, location, DRM, Play Services, and push notifications as explicit unsupported capabilities.
- [ ] Commit with `runtime：接入基础输入与应用服务`.

### Task 8: Real APK compatibility matrix and release verification

**Files:**
- Create: `docs/compatibility-matrix.md`
- Create: `scripts/verify-real-apk.sh`
- Modify: `docs/roadmap.md`
- Modify: `README.md`
- Modify: `AGENTS.md`

**Interfaces:**
- `scripts/verify-real-apk.sh <apk-path>` prints package name, version, ABI, Activity, DEX version, lifecycle result, View result, first unsupported operation, and exit status.
- `docs/compatibility-matrix.md` records verified APKs and unverified capabilities.

- [x] Add a read-only real APK verification script that never imports or mutates the source APK.
- [x] Record Airhand, one traditional View APK, one malformed APK, and one no-DEX APK.
- [ ] Separate package inspection, Activity loading, DEX execution, View construction, input, storage, network, audio, and background validation columns.
- [ ] Run all project tests, clippy, Swift build, package script, and the real APK matrix.
- [x] Verify no temporary APK copy, catalog, process, bundle, or build output remains except explicitly retained fixtures.
- [ ] Commit with `验证：建立真实 APK 兼容性矩阵`.

## Final release gate

- [ ] `git status --short` is clean after the final commit.
- [ ] Each key commit has its exact hash recorded in the release notes.
- [ ] Finder/Dock double-click, drag/drop, menu bar reopen, restart persistence, and remove-installed-app behavior are verified.
- [ ] At least one real APK reaches a real basic View tree.
- [ ] Airhand reaches the Compose bridge result with a precise supported tree or first unsupported Compose operation.
- [ ] Unsupported APKs open a diagnostic window and preserve the source file.
- [ ] No Android image or full VM is introduced.
