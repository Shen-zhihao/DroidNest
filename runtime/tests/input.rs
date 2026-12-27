mod support;

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdout, Command, Stdio};

use serde_json::{Value, json};
use support::program::{Method, with_metadata};
use support::{Attr, Element, TempDir, build_axml, manifest_element, write_zip};

struct Session {
    process: Child,
    output: BufReader<ChildStdout>,
}

impl Session {
    fn open(path: &Path) -> Self {
        let mut process = Command::new(env!("CARGO_BIN_EXE_droidnest-runtime"))
            .arg("session")
            .arg(path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let output = BufReader::new(process.stdout.take().unwrap());
        let mut session = Self { process, output };
        assert_eq!(session.next()["event"], "ready");
        session
    }

    fn next(&mut self) -> Value {
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        serde_json::from_str(&line).expect("expected session event")
    }

    fn send(&mut self, command: Value) -> Value {
        writeln!(self.process.stdin.as_mut().unwrap(), "{command}").unwrap();
        self.next()
    }

    fn start(&mut self) -> Value {
        let event = self.send(json!({"command":"start_activity"}));
        assert_eq!(event["activity"]["state"], "created", "{event}");
        let view = self.next();
        assert_eq!(self.next()["activity"]["state"], "started");
        assert_eq!(self.next()["activity"]["state"], "resumed");
        view["view"].clone()
    }

    fn click(&mut self, id: &Value) -> Value {
        let event=self.send(json!({"command":"input","requestId":"click-test","input":{"kind":"click","targetId":id,"modifiers":[]}}));
        assert_eq!(event["requestId"], "click-test", "{event}");
        event
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        drop(self.process.stdin.take());
        let _ = self.process.wait();
    }
}

// Two identical labels, two distinct instances, one listener implemented by
// the Activity. The wrong overload must never execute.
fn fixture(dir: &TempDir, callback: &[u16]) -> Session {
    widget_fixture(
        dir,
        callback,
        &[
            0x206e, 1, 0x10, 0x206e, 1, 0x20, 0x206e, 2, 0x04, 0x206e, 0, 0x41, 0x206e, 0, 0x42,
        ],
    )
}

fn widget_fixture(dir: &TempDir, callback: &[u16], instructions: &[u16]) -> Session {
    widget_with_label(dir, callback, instructions, "Clicked")
}
fn widget_with_label(
    dir: &TempDir,
    callback: &[u16],
    instructions: &[u16],
    label: &str,
) -> Session {
    let mut setup = vec![
        0x0022, 4, 0x0122, 5, 0x0222, 5, 0x031a, 11, 0x206e, 3, 0x31, 0x206e, 3, 0x32,
    ];
    setup.extend_from_slice(instructions);
    setup.push(0xe);
    let apk = dir.join("click.apk");
    let manifest = build_axml(
        &[
            manifest_element("test", None, None),
            Element::at_depth("application", vec![], 1),
            Element::at_depth(
                "activity",
                vec![Attr::android_string("name", support::ATTR_NAME, ".Main")],
                2,
            ),
        ],
        true,
    );
    let method = |owner, name, params, registers, body| Method {
        owner,
        name,
        params,
        result: 2,
        flags: 1,
        registers,
        body,
    };
    let dex = with_metadata(
        &[
            "Ltest/Main;",
            "Landroid/app/Activity;",
            "V",
            "Landroid/view/View;",
            "Landroid/widget/LinearLayout;",
            "Landroid/widget/Button;",
            "Landroid/view/View$OnClickListener;",
            "Landroid/os/Bundle;",
            "Ljava/lang/CharSequence;",
            "I",
            "Z",
        ],
        &["Tap", label],
        &[
            method(5, "setOnClickListener", &[6], 0, &[]),
            method(4, "addView", &[3], 0, &[]),
            method(1, "setContentView", &[3], 0, &[]),
            method(5, "setText", &[8], 0, &[]),
            method(0, "onCreate", &[7], 6, &setup),
            method(0, "onClick", &[], 1, &[0xff]),
            method(0, "onClick", &[3], 3, callback),
            method(5, "unknown", &[], 0, &[]),
            method(5, "setEnabled", &[10], 0, &[]),
            method(4, "removeView", &[3], 0, &[]),
            Method {
                result: 3,
                ..method(4, "getChildAt", &[9], 0, &[])
            },
            method(4, "addView", &[3, 9, 9], 0, &[]),
        ],
        &[(0, 6)],
        &[(0, 9, "count", Some(1))],
    );
    write_zip(
        &apk,
        &[("AndroidManifest.xml", &manifest), ("classes.dex", &dex)],
        true,
    );
    Session::open(&apk)
}

#[test]
fn dispatches_only_attached_listener_and_refreshes_the_clicked_instance() {
    let dir = TempDir::new();
    let mut session = fixture(&dir, &[0x001a, 12, 0x206e, 3, 2, 0x0012, 0x206e, 0, 2, 0xe]);
    assert_eq!(session.click(&json!(1))["ack"]["handled"], false);
    let view = session.start();
    let first = &view["children"][0]["targetId"];
    let second = &view["children"][1]["targetId"];
    assert!(
        first.is_u64() && second.is_u64() && first != second,
        "{view}"
    );
    for id in [json!(null), json!(4294967295u32)] {
        let response = session.click(&id);
        assert_eq!(response["ack"]["handled"], false);
        assert!(response.get("view").is_none());
    }
    let update = session.click(second);
    assert_eq!(update["ack"], json!({"handled":true,"kind":"click"}));
    assert_eq!(update["view"]["children"][0], view["children"][0]);
    assert_eq!(
        update["view"]["children"][1],
        json!({"type":"button","text":"Clicked"})
    );
    assert_eq!(session.click(second)["ack"]["handled"], false);
    let stopped = session.send(json!({"command":"stop_activity"}));
    assert_eq!(stopped["activity"]["state"], "paused");
    session.next();
    session.next();
    assert_eq!(session.click(first)["ack"]["handled"], false);
}

#[test]
fn callback_failure_never_claims_a_view_update() {
    for (body, code) in [
        (&[0x001a, 12, 0x206e, 3, 2, 0xff][..], "unsupported_opcode"),
        (&[0x106e, 7, 2, 0xe], "unsupported_method"),
        (&[0x0028], "execution_limit"),
        (&[0x0012, 0x0059, 0, 0xe], "invalid_operand"), // null field receiver
        (&[0x021f, 4, 0xe], "invalid_operand"),         // Button cannot be cast to LinearLayout
    ] {
        let dir = TempDir::new();
        let mut session = fixture(&dir, body);
        let target = session.start()["children"][0]["targetId"].clone();
        let error = session.click(&target);
        assert_eq!(error["error"]["code"], code, "{error}");
        assert!(error.get("view").is_none() && error.get("ack").is_none());
        assert_eq!(session.click(&target)["ack"]["handled"], false);
    }
}

#[test]
#[ignore = "requires samples/views APK in DROIDNEST_VIEWS_APK"]
fn java_listener_toggles_the_captured_title_and_receives_the_button() {
    let path = std::env::var_os("DROIDNEST_VIEWS_APK").unwrap();
    let mut session = Session::open(Path::new(&path));
    let initial = session.start();
    let id = &initial["children"][1]["targetId"];
    assert!(id.is_u64(), "{initial}");
    let changed = session.click(id);
    assert_eq!(changed["ack"]["handled"], true, "{changed}");
    assert_eq!(changed["view"]["children"][0]["text"], "Ready");
    assert_eq!(changed["view"]["children"][1]["text"], "Back");
    assert_eq!(changed["view"]["children"][1]["targetId"], *id);
    assert_eq!(session.click(id)["view"], initial);
}

#[test]
fn listener_receives_an_android_view_not_an_untyped_reference() {
    let dir = TempDir::new();
    let mut session = fixture(
        &dir,
        &[
            0x2020, 3, 0x0039, 3, 0xff, // button instanceof android.view.View
            0x001a, 12, 0x206e, 3, 2, 0xe,
        ],
    );
    let button = session.start()["children"][0]["targetId"].clone();
    let ack = session.click(&button);
    assert_eq!(ack["view"]["children"][0]["text"], "Clicked", "{ack}");
}

#[test]
fn disabled_and_removed_widgets_are_not_actionable() {
    let dir = TempDir::new();
    let mut session = widget_fixture(
        &dir,
        &[0xe],
        &[
            0x206e, 1, 0x10, 0x206e, 1, 0x20, 0x206e, 2, 0x04, 0x206e, 0, 0x41, 0x206e, 0, 0x42,
            0x0312, 0x206e, 8, 0x31, 0x206e, 9, 0x20,
        ],
    );
    let view = session.start();
    assert_eq!(view["children"], json!([{"type":"button","text":"Tap"}]));
}

#[test]
fn sized_add_and_get_child_return_the_same_button() {
    let dir = TempDir::new();
    let mut session = widget_fixture(
        &dir,
        &[0x001a, 12, 0x206e, 3, 2, 0xe],
        &[
            0xe312, 0x406e, 11, 0x3310, 0x206e, 2, 4, 0x0312, 0x206e, 10, 0x30, 0x020c, 0x206e, 0,
            0x42,
        ],
    );
    let view = session.start();
    assert_eq!(
        view["children"][0]["params"]["width"]["kind"],
        "wrapContent"
    );
    let target = &view["children"][0]["child"]["targetId"];
    assert!(target.is_u64(), "{view}");
    assert_eq!(
        session.click(target)["view"]["children"][0]["child"]["text"],
        "Clicked"
    );
}

#[test]
fn click_image_snapshots_use_the_host_field_name() {
    let image = droidnest_runtime::BasicView::Image {
        system_name: "photo".into(),
    };
    assert_eq!(
        serde_json::to_value(image).unwrap(),
        json!({"type":"image","systemName":"photo"})
    );
}

#[test]
fn oversized_response_returns_an_error_before_writing_any_snapshot_bytes() {
    let dir = TempDir::new();
    let mut session = widget_with_label(
        &dir,
        &[0x001a, 12, 0x206e, 3, 2, 0xe],
        &[0x206e, 1, 0x10, 0x206e, 2, 0x04, 0x206e, 0, 0x41],
        &"C".repeat(1_048_576),
    );
    let id = session.start()["children"][0]["targetId"].clone();
    let error = session.click(&id);
    assert_eq!(error["error"]["code"], "response_too_large");
    assert!(error.get("view").is_none());
    assert_eq!(session.click(&id)["ack"]["handled"], false);
}
#[test]
#[ignore = "requires samples/compose APK in DROIDNEST_COMPOSE_APK"]
fn compose_click_executes_the_compiled_lambda_and_refreshes_its_state() {
    let path = std::env::var_os("DROIDNEST_COMPOSE_APK").unwrap();
    let mut session = Session::open(Path::new(&path));
    let initial = session.start();
    let row = |root: &Value| root["child"]["children"][2]["children"].clone();
    let mut target = row(&initial)[1]["targetId"].clone();
    assert!(target.is_u64(), "{initial}");
    for (status, label) in [("Done", "Reset"), ("Ready", "Continue"), ("Done", "Reset")] {
        let event = session.click(&target);
        assert_eq!(event["ack"]["handled"], true, "{event}");
        let children = row(&event["view"]);
        assert_eq!(children[0]["text"], status);
        assert_eq!(children[1]["text"], label);
        assert_eq!(event["view"]["params"], initial["params"]);
        let next = &children[1]["targetId"];
        assert!(next.is_u64() && next != &target);
        assert_eq!(session.click(&target)["ack"]["handled"], false);
        target = next.clone();
    }
}

#[test]
#[ignore = "requires samples/compose APK in DROIDNEST_COMPOSE_APK"]
fn many_individually_bounded_clicks_do_not_exhaust_the_launch_budget() {
    let path = std::env::var_os("DROIDNEST_COMPOSE_APK").unwrap();
    let loaded = droidnest_runtime::load_apk_activity(Path::new(&path)).unwrap();
    let (mut session, _, execution) = droidnest_runtime::ActivitySession::start(&loaded).unwrap();
    let mut view = execution.root_view;
    for n in 0..300 {
        let json = serde_json::to_value(&view).unwrap();
        let row = &json["child"]["children"][2]["children"];
        assert_eq!(row[0]["text"], if n % 2 == 0 { "Ready" } else { "Done" });
        let target = row[1]["targetId"].as_u64().unwrap() as u32;
        view = session
            .click(target)
            .unwrap_or_else(|e| panic!("click {} failed: {e:?}", n + 1))
            .unwrap();
    }
}

#[test]
#[ignore = "requires samples/compose APK in DROIDNEST_COMPOSE_APK"]
fn remembers_by_key_and_discards_state_when_the_details_branch_leaves() {
    let path = std::env::var_os("DROIDNEST_COMPOSE_APK").unwrap();
    let mut session = Session::open(Path::new(&path));
    let mut view = session.start();
    let row = |root: &Value| root["child"]["children"][2]["children"].clone();
    for (index, expected) in [
        (1, vec!["Done", "Reset", "Details"]),
        (2, vec!["Completed", "Reset", "Hide"]),
        (1, vec!["Ready", "Continue"]),
        (1, vec!["Done", "Reset", "Details"]),
        (2, vec!["Completed", "Reset", "Hide"]),
        (2, vec!["Done", "Reset", "Details"]),
    ] {
        let id = row(&view)[index]["targetId"].clone();
        assert!(id.is_u64(), "{view}");
        let update = session.click(&id);
        assert_eq!(update["ack"]["handled"], true, "{update}");
        view = update["view"].clone();
        let nodes = row(&view);
        let texts = nodes
            .as_array()
            .unwrap()
            .iter()
            .map(|node| node["text"].as_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(texts, expected);
        assert_eq!(session.click(&id)["ack"]["handled"], false);
    }
}

#[test]
#[ignore = "requires Gradle/NDK samples/jni APK in DROIDNEST_JNI_APK"]
fn jni_leaf_counter_returns_values_to_the_activity_and_click_listener() {
    let path = std::env::var_os("DROIDNEST_JNI_APK").unwrap();
    let mut session = Session::open(Path::new(&path));
    let first = session.start();
    assert_eq!(first["children"][0]["text"], "JNI counter");
    assert_eq!(first["children"][1]["text"], "13", "{first}");
    let buttons = &first["children"][2]["children"];
    assert_eq!(buttons[0]["text"], "-7");
    assert_eq!(buttons[1]["text"], "+7");
    for (index, count) in [(1, "20"), (0, "13"), (0, "6"), (0, "-1"), (1, "6")] {
        let id = &buttons[index]["targetId"];
        assert!(id.is_u64());
        let event = session.click(id);
        assert_eq!(event["ack"]["handled"], true, "{event}");
        assert_eq!(event["interpretedJniCalls"], 1);
        assert_eq!(event["view"]["children"][1]["text"], count);
    }
}

#[test]
#[ignore = "requires Gradle/NDK samples/strings APK in DROIDNEST_STRINGS_APK"]
fn jni_strings_round_trip_and_use_independent_local_frames_on_each_click() {
    let path = std::env::var_os("DROIDNEST_STRINGS_APK").unwrap();
    let mut session = Session::open(Path::new(&path));
    let initial = session.start();
    let rows = &initial["children"];
    assert_eq!(rows[0]["text"], "JNI · Strings");
    assert_eq!(rows[1]["text"], "你好 🌱");
    assert_eq!(rows[2]["children"][1]["text"], "5");
    assert_eq!(rows[2]["children"][3]["text"], "13");
    let id = &rows[3]["targetId"];
    for _ in 0..32 {
        let opened = session.click(id);
        assert_eq!(opened["interpretedJniCalls"], 4, "{opened}");
        let rows = &opened["view"]["children"];
        assert_eq!(rows[1]["text"], "你好 🌱 DroidNest");
        assert_eq!(rows[2]["children"][1]["text"], "15");
        assert_eq!(rows[2]["children"][3]["text"], "23");
        assert_eq!(rows[3]["text"], "Show less");
        let closed = session.click(id);
        assert_eq!(closed["interpretedJniCalls"], 5);
        assert_eq!(closed["view"], initial);
    }
}
