mod support;

use serde_json::Value;
use std::io::Write;
use std::process::{Command, Stdio};
use support::program::{Method, with_metadata};
use support::{Attr, Element, TempDir, build_axml, manifest_element, write_zip};

fn run(application: Option<&str>, boot: &[u16], commands: &[&str]) -> Vec<Value> {
    run_with_locals(application, boot, 3, commands)
}

fn run_with_locals(
    application: Option<&str>,
    boot: &[u16],
    registers: u16,
    commands: &[&str],
) -> Vec<Value> {
    let directory = TempDir::new();
    let apk = directory.join("app.apk");
    let name = |n| Attr::android_string("name", support::ATTR_NAME, n);
    let manifest = build_axml(
        &[
            manifest_element("test", None, None),
            Element::at_depth(
                "application",
                application.map(name).into_iter().collect(),
                1,
            ),
            Element::at_depth("activity", vec![name(".Main")], 2),
            Element::at_depth("activity", vec![name(".Second")], 2),
        ],
        true,
    );
    let types = [
        "Ltest/Boot;",
        "Ltest/Main;",
        "Ltest/Second;",
        "V",
        "Ljava/lang/String;",
        "Landroid/content/Context;",
        "Landroid/app/Application;",
        "Landroid/app/Activity;",
        "Lcom/droidnest/runtime/ViewFactory;",
        "Landroid/view/View;",
        "Landroid/content/Intent;",
        "Ljava/lang/Class;",
        "Landroid/os/Bundle;",
        "Landroid/content/ContextWrapper;",
        "Ljava/lang/System;",
        "Landroid/content/SharedPreferences;",
        "Landroid/content/SharedPreferences$Editor;",
        "I",
        "Z",
    ];
    let external = |owner, name, params, result| Method {
        owner,
        name,
        params,
        result,
        flags: 1,
        registers: 0,
        body: &[],
    };
    let mut dex = with_metadata(
        &types,
        &["constructed", "attached", "ready", "redirected"],
        &[
            external(6, "<init>", &[], 3), // 0
            external(13, "attachBaseContext", &[5], 3),
            external(6, "onCreate", &[], 3),
            external(7, "getApplication", &[], 6),
            external(5, "getApplicationContext", &[], 5),
            external(8, "text", &[4], 9),
            external(7, "setContentView", &[9], 3),
            external(10, "<init>", &[5, 11], 3),
            external(7, "startActivity", &[10], 3),
            external(14, "loadLibrary", &[4], 3), // 9
            Method {
                owner: 0,
                name: "<init>",
                params: &[],
                result: 3,
                flags: 1,
                registers: 2,
                body: &[0x1070, 0, 1, 0x001a, 19, 0x105b, 1, 0xe],
            },
            Method {
                owner: 0,
                name: "attachBaseContext",
                params: &[5],
                result: 3,
                flags: 1,
                registers: 4,
                body: &[
                    0x206f, 1, 0x32, 0x2054, 1, 0x011a, 19, 0x1032, 3, 0xff, 0x001a, 20, 0x205b, 1,
                    0xe,
                ],
            },
            Method {
                owner: 0,
                name: "onCreate",
                params: &[],
                result: 3,
                flags: 1,
                registers,
                body: boot,
            },
            Method {
                owner: 1,
                name: "onCreate",
                params: &[12],
                result: 3,
                flags: 1,
                registers: 6,
                body: &[
                    // Assert the instance published by the app is the Activity's Application.
                    0x106e, 3, 4, 0x000c, 0x0162, 0, 0x1032, 3, 0xff, 0x0154, 1, 0x021a, 21, 0x2132,
                    3, 0xff, 0x011a, 22, 0x015b, 1, 0x0122, 10, 0x021c, 2, 0x3070, 7, 0x241,
                    0x206e, 8, 0x14, 0xe,
                ],
            },
            Method {
                owner: 2,
                name: "onCreate",
                params: &[12],
                result: 3,
                flags: 1,
                registers: 4,
                body: &[
                    0x106e, 4, 2, 0x000c, 0x0162, 0, 0x1032, 3, 0xff, 0x0054, 1, 0x1071, 5, 0,
                    0x000c, 0x206e, 6, 2, 0xe,
                ],
            },
            external(5, "getSharedPreferences", &[4, 17], 15), // 15
            external(15, "edit", &[], 16),
            external(16, "putString", &[4, 4], 16),
            external(16, "apply", &[], 3),
            external(15, "getString", &[4, 4], 4),
            external(15, "contains", &[4], 18),
            external(15, "getInt", &[4, 17], 17),
        ],
        &[],
        &[(0, 0, "instance", Some(9)), (0, 4, "label", Some(1))],
    );
    let class_defs = u32::from_le_bytes(dex[0x64..0x68].try_into().unwrap()) as usize;
    for (index, parent) in [6u32, 7, 7].into_iter().enumerate() {
        let offset = class_defs + index * 32 + 8;
        dex[offset..offset + 4].copy_from_slice(&parent.to_le_bytes());
    }
    write_zip(
        &apk,
        &[("AndroidManifest.xml", &manifest), ("classes.dex", &dex)],
        true,
    );
    let mut child = Command::new(env!("CARGO_BIN_EXE_droidnest-runtime"))
        .arg("session")
        .arg(&apk)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    for command in commands {
        writeln!(input, "{}", serde_json::json!({"command":command})).unwrap();
    }
    drop(input);
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|s| serde_json::from_str(s).unwrap())
        .collect()
}

const BOOT: &[u16] = &[
    0x106f, 2, 2, 0x2054, 1, 0x011a, 20, 0x1032, 3, 0xff, 0x0269, 0, 0x001a, 21, 0x205b, 1, 0xe,
];

#[test]
fn application_precedes_activity_and_shares_identity_across_redirects() {
    for name in [".Boot", "Boot", "test.Boot"] {
        let events = run(
            Some(name),
            BOOT,
            &["start_activity", "start_activity", "shutdown"],
        );
        assert_eq!(
            events[0]["data"]["applicationClass"], "test.Boot",
            "{events:?}"
        );
        assert_eq!(
            events[1]["activity"]["className"], "test.Second",
            "{events:?}"
        );
        assert_eq!(events[2]["view"]["text"], "redirected");
        assert_eq!(events[5]["error"]["code"], "activity_already_started");
    }
}

#[test]
fn unknown_application_fails_before_activity_creation() {
    let events = run(Some(".Absent"), BOOT, &["start_activity", "shutdown"]);
    assert_eq!(events[1]["error"]["code"], "application_class_missing");
    assert!(
        events
            .iter()
            .all(|e| e["event"] != "activity" && e["event"] != "view")
    );
}

#[test]
fn unsupported_startup_never_launches_an_activity_or_loads_native_code() {
    let events = run(
        Some(".Boot"),
        &[0x001a, 19, 0x1071, 9, 0, 0xe],
        &["start_activity", "start_activity", "shutdown"],
    );
    assert_eq!(
        events[1]["error"]["code"], "application_startup_failed",
        "{events:?}"
    );
    assert_eq!(
        events[1]["error"]["startup"]["operation"],
        "Ljava/lang/System;->loadLibrary"
    );
    assert_eq!(events[1]["error"]["startup"]["programCounter"], 2);
    assert_eq!(events[1], events[2]);
    assert_eq!(events[3]["event"], "stopped");
    assert_eq!(events.len(), 4);
}

#[test]
fn ready_and_shutdown_do_not_run_application_code() {
    let events = run(Some(".Boot"), &[0x0028], &["shutdown"]);
    assert_eq!(events[0]["data"]["applicationClass"], "test.Boot");
    assert!(events.iter().all(|e| e["event"] != "error"));
}

#[test]
fn preferences_apply_only_in_the_owning_file_and_launch() {
    // v2 is this. v0 is the file, v1 the key, v3 the editor and v4 the value.
    let code = [
        0x001a, 19, 0x0112, 0x306e, 15, 0x102, 0x000c, 0x011a, 20, 0x2072, 20, 0x10, 0x030a,
        0x0338, 3, 0xff, 0x1072, 16, 0, 0x030c, 0x041a, 21, 0x3072, 17, 0x413, 0x2072, 20, 0x10,
        0x040a, 0x0438, 3, 0xff, 0x1072, 18, 3, 0x0412, 0x3072, 19, 0x410, 0x040c, 0x245b, 1,
        0x0269, 0, 0x001a, 22, 0x0312, 0x306e, 15, 0x302, 0x000c, 0x2072, 20, 0x10, 0x030a, 0x0338,
        3, 0xff, 0xe,
    ];
    // Reserve two additional locals, moving the receiver down to v2.
    let mut body = vec![0x5207];
    body.extend(code);
    for _ in 0..2 {
        let events = run_with_locals(Some(".Boot"), &body, 6, &["start_activity", "shutdown"]);
        assert_eq!(events[2]["view"]["text"], "redirected", "{events:?}");
    }
}

#[test]
fn application_init_has_the_same_execution_budget_as_activity() {
    let events = run(Some(".Boot"), &[0x0028], &["start_activity", "shutdown"]);
    assert_eq!(events[1]["error"]["code"], "execution_limit");
    assert_eq!(events[1]["error"]["startup"]["phase"], "onCreate");
    assert_eq!(events[2]["event"], "stopped");
}

#[test]
#[ignore = "requires Airhand 1.0.3 in DROIDNEST_AIRHAND_APK"]
fn airhand_reaches_application_on_create_before_any_activity() {
    let apk = std::env::var_os("DROIDNEST_AIRHAND_APK").expect("set DROIDNEST_AIRHAND_APK");
    let loaded = droidnest_runtime::load_apk_activity(std::path::Path::new(&apk)).unwrap();
    assert_eq!(loaded.application_class, "app.airhand.android.AirhandApp");
    let failure = droidnest_runtime::launch_apk(&loaded).unwrap_err();
    let droidnest_runtime::InterpreterError::Startup(error) = failure else {
        panic!("{failure:?}")
    };
    assert_eq!(error.phase, "onCreate", "{error:?}");
    assert_eq!(error.cause, "native_library_unsupported");
    assert_eq!(
        error.operation, "Ljava/lang/System;->loadLibrary",
        "{error:?}"
    );
    assert_eq!(
        error.method.as_deref(),
        Some("Lapp/airhand/android/core/Native;-><clinit>")
    );
    assert_eq!(error.program_counter, Some(9));
    assert_eq!(error.opcode, Some(0x71));
}

#[test]
fn a_null_preference_default_is_not_a_nonempty_placeholder() {
    let body = [
        0x5207, 0x001a, 19, 0x0112, 0x306e, 15, 0x102, 0x000c, 0x011a, 20, 0x0412, 0x3072, 19,
        0x410, 0x040c, 0x0438, 3, 0xff, 0x0269, 0, 0x001a, 21, 0x205b, 1, 0xe,
    ];
    let events = run_with_locals(Some(".Boot"), &body, 6, &["start_activity", "shutdown"]);
    assert_eq!(events[2]["view"]["text"], "redirected");
}

// The Application also implements ThreadFactory. The worker writes its thread
// name into a static that MainActivity reads as its title.
fn worker_launch(task: &[u16]) -> droidnest_runtime::LoadedActivity {
    let types = [
        "Ltest/Boot;",
        "Ltest/Main;",
        "Ltest/Job;",
        "Landroid/app/Application;",
        "Landroid/app/Activity;",
        "Landroid/os/Bundle;",
        "Ljava/util/concurrent/ThreadFactory;",
        "Ljava/util/concurrent/Executors;",
        "Ljava/util/concurrent/ExecutorService;",
        "Ljava/lang/Runnable;",
        "Ljava/lang/Thread;",
        "Ljava/lang/String;",
        "V",
        "Lcom/droidnest/runtime/ViewFactory;",
        "Landroid/view/View;",
        "Ljava/lang/Object;",
        "Landroid/content/Context;",
    ];
    let external = |owner, name, params, result| Method {
        owner,
        name,
        params,
        result,
        flags: 1,
        registers: 0,
        body: &[],
    };
    let bytes = with_metadata(
        &types,
        &["worker"],
        &[
            external(3, "<init>", &[], 12),
            external(7, "newSingleThreadExecutor", &[6], 8),
            external(8, "execute", &[9], 12),
            external(10, "<init>", &[9, 11], 12),
            external(10, "currentThread", &[], 10),
            external(10, "getName", &[], 11),
            external(13, "text", &[11], 14),
            external(4, "setContentView", &[14], 12),
            external(15, "<init>", &[], 12),
            Method {
                owner: 0,
                name: "<init>",
                params: &[],
                result: 12,
                flags: 1,
                registers: 1,
                body: &[0x1070, 0, 0, 0xe],
            },
            Method {
                owner: 2,
                name: "<init>",
                params: &[],
                result: 12,
                flags: 1,
                registers: 1,
                body: &[0x1070, 8, 0, 0xe],
            },
            Method {
                owner: 0,
                name: "onCreate",
                params: &[],
                result: 12,
                flags: 1,
                registers: 3,
                body: &[
                    0x1071, 1, 2, 0x000c, 0x0122, 2, 0x1070, 10, 1, 0x2072, 2, 0x10, 0xe,
                ],
            },
            Method {
                owner: 0,
                name: "newThread",
                params: &[9],
                result: 10,
                flags: 1,
                registers: 4,
                body: &[0x0022, 10, 0x011a, 17, 0x3070, 3, 0x130, 0x0011],
            },
            Method {
                owner: 2,
                name: "run",
                params: &[],
                result: 12,
                flags: 1,
                registers: 2,
                body: task,
            },
            Method {
                owner: 1,
                name: "onCreate",
                params: &[5],
                result: 12,
                flags: 1,
                registers: 3,
                body: &[0x0062, 0, 0x1071, 6, 0, 0x000c, 0x206e, 7, 1, 0xe],
            },
            Method {
                owner: 2,
                name: "finish",
                params: &[],
                result: 12,
                flags: 1,
                registers: 1,
                body: &[0xff],
            },
            external(16, "getPackageName", &[], 11),
        ],
        &[(0, 6), (2, 9)],
        &[(0, 11, "title", Some(9))],
    );
    let mut dex = droidnest_runtime::DexFile::parse(&bytes).unwrap();
    for (class, parent) in dex.classes.iter_mut().zip([3, 4, 15]) {
        class.superclass = Some(types[parent].into());
    }
    droidnest_runtime::LoadedActivity {
        package_name: "test".into(),
        application_class: "test.Boot".into(),
        class_name: "test.Main".into(),
        dex_version: dex.version.clone(),
        declared_method_count: dex.method_count,
        on_create_code_units: None,
        dex,
        resources: None,
    }
}

const WRITE_WORKER_NAME: &[u16] = &[0x0071, 4, 0, 0x000c, 0x106e, 5, 0, 0x000c, 0x0069, 0, 0xe];

fn startup_failure(
    loaded: &droidnest_runtime::LoadedActivity,
) -> Box<droidnest_runtime::ApplicationFailure> {
    match droidnest_runtime::launch_apk(loaded) {
        Err(droidnest_runtime::InterpreterError::Startup(failure)) => failure,
        other => panic!("expected startup failure, got {other:?}"),
    }
}

#[test]
fn startup_jobs_run_before_activity_and_propagate_their_own_failures() {
    let (_, result) = droidnest_runtime::launch_apk(&worker_launch(WRITE_WORKER_NAME)).unwrap();
    assert_eq!(
        result.root_view,
        droidnest_runtime::BasicView::text("worker")
    );
    let failure = startup_failure(&worker_launch(&[0x0028]));
    assert_eq!(failure.phase, "queuedTask");
    assert_eq!(failure.cause, "execution_limit");
    // A method named finish on the guest's Runnable must still execute.
    let failure = startup_failure(&worker_launch(&[0x106e, 15, 1, 0xe]));
    assert_eq!(failure.phase, "queuedTask");
    assert_eq!(failure.method.as_deref(), Some("Ltest/Job;->finish"));
    assert_eq!(failure.cause, "unsupported_opcode");
}

#[test]
fn application_must_extend_application_and_implement_declared_lifecycle_methods() {
    let mut loaded = worker_launch(WRITE_WORKER_NAME);
    let boot = &mut loaded.dex.classes[0];
    boot.interfaces.push(boot.superclass.take().unwrap());
    assert_eq!(startup_failure(&loaded).cause, "invalid_application_class");
    let mut loaded = worker_launch(WRITE_WORKER_NAME);
    let on_create = loaded.dex.classes[0]
        .methods
        .iter_mut()
        .find(|m| m.name == "onCreate")
        .unwrap();
    on_create.access_flags |= 0x100; // ACC_NATIVE
    on_create.code = None;
    let failure = startup_failure(&loaded);
    assert_eq!(failure.phase, "onCreate");
    assert_eq!(failure.cause, "unsupported_method");
    assert_eq!(failure.operation, "Ltest/Boot;->onCreate");
    assert!(failure.program_counter.is_none());
}

#[test]
fn application_cannot_use_its_context_before_attach() {
    let mut loaded = worker_launch(WRITE_WORKER_NAME);
    let constructor = loaded.dex.classes[0]
        .methods
        .iter_mut()
        .find(|m| m.name == "<init>")
        .unwrap();
    constructor.code.as_mut().unwrap().instructions = vec![0x1070, 0, 0, 0x106e, 16, 0, 0xe];
    let failure = startup_failure(&loaded);
    assert_eq!(failure.phase, "<init>");
    assert_eq!(failure.cause, "invalid_operand");
}

#[test]
#[ignore = "requires samples/views APK in DROIDNEST_VIEWS_APK"]
fn java_views_use_distinct_base_contexts_and_shared_application_preferences() {
    use droidnest_runtime::BasicView;
    let apk = std::env::var_os("DROIDNEST_VIEWS_APK").expect("set DROIDNEST_VIEWS_APK");
    let loaded = droidnest_runtime::load_apk_activity(std::path::Path::new(&apk)).unwrap();
    assert_eq!(
        loaded.application_class,
        "dev.droidnest.views.SampleApplication"
    );
    let (activity, execution) = droidnest_runtime::launch_apk(&loaded).unwrap();
    assert_eq!(activity, "dev.droidnest.views.MainActivity");
    let BasicView::Column { children, .. } = execution.root_view else {
        panic!("{execution:?}")
    };
    assert_eq!(
        children,
        [
            BasicView::text("dev.droidnest.views"),
            BasicView::Button {
                text: "Continue".into()
            }
        ]
    );
}

#[test]
fn native_worker_has_no_fictitious_instruction_location() {
    let mut loaded = worker_launch(WRITE_WORKER_NAME);
    let run = loaded.dex.classes[2]
        .methods
        .iter_mut()
        .find(|m| m.name == "run")
        .unwrap();
    run.access_flags |= 0x100;
    run.code = None;
    let error = startup_failure(&loaded);
    assert_eq!(error.phase, "queuedTask");
    assert_eq!(error.method.as_deref(), Some("Ltest/Job;->run"));
    assert_eq!(
        (error.opcode, error.program_counter, error.depth),
        (None, None, None)
    );
}
