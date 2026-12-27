# DroidNest Next Runtime Stages Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 在当前 APK 安装、Activity 重定向、基础资源布局和 Compose 诊断基础上，连续推进五个可验收阶段，让真实 APK 的基础界面、输入和兼容性诊断形成稳定闭环。

**Architecture:** 继续使用 Rust 作为 APK/DEX/资源/Framework 适配层，SwiftUI/AppKit 作为安装、窗口、输入和渲染层。每个阶段都通过现有 JSON session 传递结构化结果，保留真实执行与诊断降级的区别，不引入 Android 系统镜像。

**Tech Stack:** Rust 1.88+、Cargo、Serde、ZIP、AXML、DEX、Swift 6、SwiftUI、AppKit、Foundation。

**Spec:** `docs/roadmap.md`、`docs/runtime-protocol.md`、`docs/compatibility-matrix.md`、`AGENTS.md` 和当前用户目标。

## Global Constraints

- 不引入 Android 系统镜像、完整 Android VM、Play Store 或 Google Play Services。
- 任何 unsupported opcode、缺失资源或未实现 Framework 都必须产生结构化诊断，不能伪造真实渲染成功。
- APK 源文件只读，安装副本归属 `~/Library/Application Support/DroidNest/Imports/`。
- 验证结束后删除本轮临时 APK、catalog、构建目录、日志和进程，保留已注册的可复用 fixture。
- 每个阶段先写失败测试，再实现，再运行局部测试和全量测试，完成后独立提交。
- 每个阶段提交前执行 `git diff --check`、Rust formatter/lint/test、Swift test/build 和真实边界检查。

## Review Focus

- **调用签名**。35c/3rc 方法参数、返回类型和宽寄存器必须与真实 DEX 编码一致。
- **资源边界**。资源 ID、布局文件、默认配置和缺失文件必须产生可区分的结果。
- **Compose 降级**。Compose 内部 helper 未支持时必须保留最小 View 或首个阻塞调用，不得报告完整界面成功。
- **输入归属**。多窗口下点击、键盘、剪贴板和停止操作必须只影响对应 APK session。
- **真实 APK 证据**。每阶段的 Airhand 结果要记录 ready、Activity、View、错误、停止和清理状态。
- **Activity 身份**。launch Activity 和当前 active Activity 必须分别记录，host 校验重定向后的 lifecycle class 不能继续硬编码为 launch class。

## Current Baseline

- [x] APK 导入、持久化、去重、删除、Finder/Dock、拖放和菜单栏。
- [x] DEX header、Manifest、Activity 重定向、常用寄存器指令和基础标准 View 桥接。
- [x] `resources.arsc` 基础字符串、编译版 AXML 布局膨胀和资源布局加载。
- [x] Compose 基础 ViewBuilder、诊断 View 和多 APK session coordinator。
- [x] Airhand 已进入真实目标 `TvActivity` 的 `created → view → started → resumed`，宿主已区分启动类和当前类。该记录来自早期 Activity 单独验证。完整启动的当前阻塞点见下文。

### Stage 1: Make DEX execution typed and bounded

**Files:**
- Modify: `runtime/src/dex.rs`
- Modify: `runtime/src/interpreter.rs`
- Modify: `runtime/src/protocol.rs`
- Test: `runtime/tests/dex.rs`
- Test: `runtime/tests/activity.rs`

**Interfaces:**
- `DexMethodReference { declaring_class, name, return_type, parameter_types }`
- `ActivityExecution { launch_activity_class, active_activity_class, root_view, executed_instructions, next_activity_class }`
- `InterpreterError::ExecutionLimit`
- `interpret_activity_on_create(...) -> Result<ActivityExecution, InterpreterError>`

- [x] Parse proto return and parameter types into `DexMethodReference`.
- [x] Distinguish void, object, integer and wide method results in `move-result*`.
- [x] Add a hard instruction count and call depth limit with stable `execution_limit` diagnostics.
- [ ] Add tests for malformed branches, loop limits, 35c/3rc calls, and wide register pairs.
- [x] Propagate nested method failures with the original method, opcode, program counter and call depth instead of converting them to a generic object placeholder.
- [ ] Keep unknown external calls as typed placeholders only when the return shape is known.
- [x] Add protocol fields for `launchActivity` and `activeActivity`, and make Swift accept redirected lifecycle events.
- [x] Run Airhand and record the first new boundary.
- [ ] Commit with `runtime：建立有类型和上限的 DEX 执行边界`.

### Stage 2: Finish resource-backed traditional Views

**Files:**
- Modify: `runtime/src/axml.rs`
- Modify: `runtime/src/resources.rs`
- Modify: `runtime/src/layout.rs`
- Modify: `runtime/src/activity.rs`
- Modify: `runtime/src/interpreter.rs`
- Test: `runtime/tests/resources.rs`
- Test: `runtime/tests/layout.rs`

**Interfaces:**
- `RuntimeResources::resolve_layout(resource_id: u32) -> Option<&[u8]>`
- `inflate_layout(resources: &ResourceTable, xml: &[u8]) -> Result<BasicView, LayoutError>`
- `interpret_activity_on_create_with_resources(...)`

- [x] Resolve `layout_width`, `layout_height`, `padding`, `orientation`, text references and image references.
- [x] Add a `LayoutParams` model with `wrapContent`, `matchParent`, and bounded dp values, then render those values in SwiftUI.
- [x] Route `Activity.setContentView(int)` through the loaded resource layout bytes.
- [x] Preserve clear errors for missing layout IDs, malformed XML and unsupported View names.
- [ ] Add a synthetic APK with a compiled layout and validate its JSON View tree.
- [ ] Validate one real traditional View APK when a reproducible local fixture is available. Otherwise record the environment prerequisite and keep synthetic coverage separate.
- [x] Commit with `runtime：完成资源驱动的传统 View 渲染`.

### Stage 3: Compose host bridge with explicit fallback

**Files:**
- Modify: `runtime/src/compose.rs`
- Modify: `runtime/src/interpreter.rs`
- Modify: `runtime/src/view.rs`
- Modify: `runtime/src/protocol.rs`
- Modify: `macOS/Sources/DroidNest/ActivityWindowView.swift`
- Test: `runtime/tests/compose.rs`
- Test: `macOS/Tests/DroidNestCoreTests/RustRuntimeSessionTests.swift`

**Interfaces:**
- `ComposeBridge::begin_content() -> ComposeNodeBuilder`
- `ComposeNodeBuilder::{text, button, column, row, spacer, finish}`
- `RuntimeViewNode` keeps `diagnostic` as a distinct root type.

Compose preflight must use the Airhand call trace and record the first blocking method. The bridge may produce a basic tree only when the reachable primitive path is verified. A diagnostic result is the accepted outcome for an unreachable or unsupported Composer path.

- [x] Trace Compose method families and preserve the first unsupported method in diagnostic data.
- [x] Recognize `ComposeView`, `setContent`, basic Text/Column/Row/Button/Spacer calls and simple padding/spacing values.
- [x] Convert direct reachable Compose primitives into the existing View tree.
- [x] Keep one initial composition pass with no general Composer snapshot/recomposition engine.
- [x] Verify Airhand emits a precise diagnostic containing the blocking method.
- [x] Commit with `runtime：接入 Compose 基础控件桥接`.

### Application initialization and first-frame verification

- [x] Resolve the manifest Application, run class initialization, the constructor, `attachBaseContext` and `onCreate` before the Activity, and share one bounded execution across redirects.
- [x] Resolve DEX field declarations and static values. Preserve guest overrides, class initialization order and distinct Activity base contexts.
- [x] Validate in-memory SharedPreferences and simple queued tasks. Confirm that Kotlin Compose and Java Views render application-provided values through the packaged helper.
- [x] Record the [Airhand startup failure](../../compatibility-matrix.md) at `Native.<clinit>` calling `System.loadLibrary("airhand_android")`. It blocks before Activity creation. Keep Activity-only probes separate.
- [x] Implement verified guest button callbacks and a View refresh in the Java sample. Keep unsupported input explicitly unhandled.
- [x] Dispatch verified Material 3 Button callbacks, refresh Activity-owned scalar state and reject stale target IDs. Exercise sustained interaction while preserving per-event limits.
- [x] Support state created in the content callback with `remember`, including slot identity and disposal when a branch disappears.
- [x] Assess the Android JNI dependencies required by Airhand before attempting native execution. Keep unsupported native calls as launch failures.
- [x] Add optional JNI export and ELF dependency diagnostics to the real APK verifier and check both Airhand ABIs.
- [x] Validate a minimal JNI call in the isolated runtime process using the NDK counter, a same-DEX comparison build and a rejected initialization hook. The interpreter reads guest instruction bytes without executing them on the host CPU.
- [x] Add a controlled `JNIEnv` string fixture and verify null handling and reference lifetime before attempting Android logging or other platform dependencies.
- [ ] Validate a bounded Android logging call against an isolated NDK sample. Keep unrelated native imports, unsupported initialization and unrecognized calls blocked.

### Stage 4: Basic input and per-window services

**Files:**
- Create: `runtime/src/services.rs`
- Modify: `runtime/src/main.rs`
- Modify: `runtime/src/protocol.rs`
- Modify: `macOS/Sources/DroidNestCore/RustRuntimeSession.swift`
- Modify: `macOS/Sources/DroidNest/ActivityWindowView.swift`
- Modify: `macOS/Sources/DroidNestCore/RuntimeSessionCoordinator.swift`
- Test: `runtime/tests/services.rs`
- Test: `macOS/Tests/DroidNestCoreTests/RuntimeSessionCoordinatorTests.swift`

**Interfaces:**
- `RuntimeCommand::{Input, Clipboard, Shutdown}` with JSON request IDs and explicit payloads.
- `InputEvent { requestId, kind, x, y, key, modifiers }`
- `RuntimeEvent::{InputAck, ClipboardResult, Error}` with the same request ID.
- `RuntimeServiceState` owns per-session clipboard and storage root.

- [x] Add click and key event protocol messages with request IDs.
- [x] Document the exact JSON lines in `docs/runtime-protocol.md` before implementing callers.
- [x] Send SwiftUI Button clicks and keyboard events only to the owning artifact session.
- [x] Add clipboard read/write and per-APK storage paths with path traversal protection.
- [x] Verify stopping one window leaves other sessions alive.
- [x] Commit with `宿主：接入基础输入与应用服务`.

### Stage 5: Full real APK acceptance and release package

**Files:**
- Modify: `scripts/verify-real-apk.sh`
- Modify: `docs/compatibility-matrix.md`
- Modify: `README.md`
- Modify: `docs/roadmap.md`
- Test: real APK runs for Airhand and the strongest locally available traditional View APK.

- [x] Run Rust/Swift full suites, clippy, builds and temporary app-bundle packaging checks.
- [x] Verify the macOS delegate callbacks with both sample APKs, including pending requests, duplicate opens, failed imports, same-package replacement and catalog reload.
- [ ] Verify Launch Services file-open behavior in a real Finder/Dock session.
- [x] Record package, version, ABI, target Activity, lifecycle, View tree, first unsupported operation and cleanup for Airhand.
- [x] Make the script fail on error events, separate diagnostic View from rendered View, and expose `firstUnsupportedOperation` in its JSON result.
- [x] Verify no temporary test resource remains except explicitly retained fixture files.
- [ ] Commit with `验证：完成 APK 兼容性验收与发布包`.
- [ ] Push the plan branch after the final commit and record the remote branch and commit hash.

## Final Gate

- [ ] Finder/Dock/dnd/menu bar import and restart persistence pass.
- [x] At least one traditional APK renders a real basic View tree. The SDK-built Java sample displays a TextView and Button.
- [x] Full Airhand launch reports the first startup blocker. Activity-only tests continue to check the Compose path.
- [x] Input and clipboard transport behavior is scoped per session.
- [x] Compatibility matrix and release package checks are current.
