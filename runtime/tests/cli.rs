mod support;

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Output, Stdio};

use serde_json::Value;
use support::{
    Attr, Element, TempDir, build_axml, build_minimal_view_dex, manifest_element, write_zip,
};

fn runtime() -> Command {
    Command::new(env!("CARGO_BIN_EXE_droidnest-runtime"))
}

fn run(arguments: &[&str]) -> Output {
    runtime()
        .args(arguments)
        .output()
        .expect("run runtime binary")
}

fn parse_json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "stdout is not JSON ({error}): {}",
            String::from_utf8_lossy(&output.stdout)
        )
    })
}

fn write_cli_apk(directory: &TempDir) -> std::path::PathBuf {
    let class_name = "Lcom/example/cli/MainActivity;";
    let manifest = build_axml(
        &[
            manifest_element("com.example.cli", Some(12), Some("3.4.5")),
            Element::at_depth(
                "uses-permission",
                vec![Attr::android_string(
                    "name",
                    support::ATTR_NAME,
                    "android.permission.INTERNET",
                )],
                1,
            ),
            application_element_at_depth(1),
            Element::at_depth(
                "activity",
                vec![Attr::android_string(
                    "name",
                    support::ATTR_NAME,
                    ".MainActivity",
                )],
                2,
            ),
            Element::at_depth("intent-filter", Vec::new(), 3),
            Element::at_depth(
                "action",
                vec![Attr::android_string(
                    "name",
                    support::ATTR_NAME,
                    "android.intent.action.MAIN",
                )],
                4,
            ),
            Element::at_depth(
                "category",
                vec![Attr::android_string(
                    "name",
                    support::ATTR_NAME,
                    "android.intent.category.LAUNCHER",
                )],
                4,
            ),
        ],
        true,
    );
    let dex = build_minimal_view_dex(class_name, "Landroid/app/Activity;");
    let path = directory.join("cli.apk");
    write_zip(
        &path,
        &[
            ("AndroidManifest.xml", &manifest),
            ("lib/arm64-v8a/libcli.so", b"elf"),
            ("classes.dex", &dex),
        ],
        true,
    );
    path
}

fn application_element_at_depth(depth: usize) -> support::Element {
    support::Element::at_depth("application", Vec::new(), depth)
}

#[test]
fn inspect_prints_success_json_with_camel_case_fields() {
    let directory = TempDir::new();
    let path = write_cli_apk(&directory);
    let path_text = path.to_str().expect("utf-8 path");

    let output = run(&["inspect", path_text]);

    assert!(output.status.success());
    let json = parse_json(&output);
    assert_eq!(json["ok"], true);
    assert!(json.get("error").is_none());
    assert_eq!(json["data"]["packageName"], "com.example.cli");
    assert_eq!(json["data"]["versionCode"], 12);
    assert_eq!(json["data"]["versionName"], "3.4.5");
    assert_eq!(json["data"]["abis"], serde_json::json!(["arm64-v8a"]));
    assert_eq!(
        json["data"]["permissions"],
        serde_json::json!(["android.permission.INTERNET"])
    );
}

#[test]
fn inspect_prints_null_for_missing_optional_values() {
    let directory = TempDir::new();
    let manifest = build_axml(&[manifest_element("com.example.minimal", None, None)], true);
    let path = directory.join("minimal.apk");
    write_zip(&path, &[("AndroidManifest.xml", &manifest)], true);
    let path_text = path.to_str().expect("utf-8 path");

    let output = run(&["inspect", path_text]);

    assert!(output.status.success());
    let json = parse_json(&output);
    assert_eq!(json["ok"], true);
    assert_eq!(json["data"]["versionCode"], Value::Null);
    assert_eq!(json["data"]["versionName"], Value::Null);
    assert_eq!(json["data"]["abis"], serde_json::json!([]));
    assert_eq!(json["data"]["permissions"], serde_json::json!([]));
}

#[test]
fn inspect_reports_stable_error_json_and_exit_code_one() {
    let directory = TempDir::new();
    let missing = directory.join("missing.apk");
    let missing_text = missing.to_str().expect("utf-8 path");

    let output = run(&["inspect", missing_text]);

    assert_eq!(output.status.code(), Some(1));
    let json = parse_json(&output);
    assert_eq!(json["ok"], false);
    assert!(json.get("data").is_none());
    assert_eq!(json["error"]["code"], "package_not_found");
    assert!(
        json["error"]["message"]
            .as_str()
            .is_some_and(|message| !message.is_empty())
    );
}

#[test]
fn inspect_reports_unsupported_package_kind() {
    let directory = TempDir::new();
    let manifest = build_axml(&[manifest_element("com.example.cli", None, None)], true);
    let path = directory.join("bundle.xapk");
    write_zip(&path, &[("AndroidManifest.xml", &manifest)], true);
    let path_text = path.to_str().expect("utf-8 path");

    let output = run(&["inspect", path_text]);

    assert_eq!(output.status.code(), Some(1));
    let json = parse_json(&output);
    assert_eq!(json["ok"], false);
    assert_eq!(json["error"]["code"], "unsupported_package_kind");
}

#[test]
fn inspect_reports_missing_manifest() {
    let directory = TempDir::new();
    let path = directory.join("no-manifest.apk");
    write_zip(&path, &[("classes.dex", b"dex")], true);
    let path_text = path.to_str().expect("utf-8 path");

    let output = run(&["inspect", path_text]);

    assert_eq!(output.status.code(), Some(1));
    let json = parse_json(&output);
    assert_eq!(json["ok"], false);
    assert_eq!(json["error"]["code"], "manifest_missing");
}

#[test]
fn invalid_invocations_print_error_json_and_exit_code_two() {
    for arguments in [vec![], vec!["inspect"], vec!["unknown", "path"]] {
        let output = run(&arguments);
        assert_eq!(output.status.code(), Some(2), "arguments: {arguments:?}");
        let json = parse_json(&output);
        assert_eq!(json["ok"], false);
        assert_eq!(json["error"]["code"], "invalid_arguments");
        assert!(json.get("data").is_none());
    }
}

#[test]
fn help_and_version_are_plain_text() {
    let help = run(&["--help"]);
    assert!(help.status.success());
    let help_text = String::from_utf8(help.stdout).expect("utf-8 help");
    assert!(help_text.contains("inspect"));

    let version = run(&["--version"]);
    assert!(version.status.success());
    let version_text = String::from_utf8(version.stdout).expect("utf-8 version");
    assert!(version_text.contains("droidnest-runtime 0.1.0"));
}

#[test]
fn inspect_reads_real_zip_from_disk_without_mutating_it() {
    let directory = TempDir::new();
    let path = write_cli_apk(&directory);
    let before = fs::read(&path).expect("read fixture before inspection");
    let path_text = path.to_str().expect("utf-8 path");

    let output = run(&["inspect", path_text]);

    assert!(output.status.success());
    let after = fs::read(&path).expect("read fixture after inspection");
    assert_eq!(before, after);
}

#[test]
fn session_performs_ready_handshake_and_stops_on_command() {
    let directory = TempDir::new();
    let path = write_cli_apk(&directory);
    let path_text = path.to_str().expect("utf-8 path");

    let mut child = runtime()
        .args(["session", path_text])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn runtime session");
    let stdout = child.stdout.take().expect("session stdout");
    let mut reader = BufReader::new(stdout);
    let mut line = String::new();
    reader.read_line(&mut line).expect("read ready event");
    let ready: Value = serde_json::from_str(line.trim()).expect("parse ready event");
    assert_eq!(ready["event"], "ready");
    assert_eq!(ready["data"]["package"]["packageName"], "com.example.cli");
    assert_eq!(
        ready["data"]["activity"]["className"],
        "com.example.cli.MainActivity"
    );
    assert_eq!(
        ready["data"]["launchActivity"],
        "com.example.cli.MainActivity"
    );
    assert_eq!(ready["data"]["activity"]["onCreateCodeUnits"], 30);

    let mut stdin = child.stdin.take().expect("session stdin");
    stdin
        .write_all(
            br#"{"command":"input","requestId":"input-1","input":{"kind":"pointerDown","x":10,"y":20,"key":null,"modifiers":[]}}
"#,
        )
        .expect("write input command");
    stdin.flush().expect("flush input command");
    line.clear();
    reader.read_line(&mut line).expect("read input ack");
    let ack: Value = serde_json::from_str(line.trim()).expect("parse input ack");
    assert_eq!(ack["event"], "ack");
    assert_eq!(ack["requestId"], "input-1");
    assert_eq!(ack["ack"]["kind"], "pointerDown");

    stdin
        .write_all(
            br#"{"command":"input","requestId":"key-1","input":{"kind":"keyDown","x":null,"y":null,"key":"a","modifiers":["command"]}}
"#,
        )
        .expect("write key input command");
    stdin.flush().expect("flush key input command");
    line.clear();
    reader.read_line(&mut line).expect("read key input ack");
    let key_ack: Value = serde_json::from_str(line.trim()).expect("parse key input ack");
    assert_eq!(key_ack["event"], "ack");
    assert_eq!(key_ack["requestId"], "key-1");
    assert_eq!(key_ack["ack"]["kind"], "keyDown");
    assert_eq!(key_ack["ack"]["handled"], false);

    stdin
        .write_all(
            br#"{"command":"input","requestId":"key-1-up","input":{"kind":"keyUp","x":null,"y":null,"key":"a","modifiers":["command"]}}
"#,
        )
        .expect("write key up command");
    stdin.flush().expect("flush key up command");
    line.clear();
    reader.read_line(&mut line).expect("read key up ack");
    let key_up_ack: Value = serde_json::from_str(line.trim()).expect("parse key up ack");
    assert_eq!(key_up_ack["event"], "ack");
    assert_eq!(key_up_ack["requestId"], "key-1-up");
    assert_eq!(key_up_ack["ack"]["kind"], "keyUp");
    assert_eq!(key_up_ack["ack"]["handled"], false);

    stdin
        .write_all(b"{\"command\":\"start_activity\"}\n")
        .expect("write start command");
    stdin.flush().expect("flush start command");

    line.clear();
    reader.read_line(&mut line).expect("read created event");
    let created: Value = serde_json::from_str(line.trim()).expect("parse created event");
    assert_eq!(created["event"], "activity");
    assert_eq!(created["activity"]["state"], "created");

    line.clear();
    reader.read_line(&mut line).expect("read view event");
    let view: Value = serde_json::from_str(line.trim()).expect("parse view event");
    assert_eq!(view["event"], "view");
    assert_eq!(
        view["view"],
        serde_json::json!({
            "type": "column",
            "children": [
                {"type": "text", "text": "Hello from DroidNest"},
                {"type": "button", "text": "Tap me"}
            ],
            "spacing": 12,
            "padding": 20
        })
    );

    for expected_state in ["started", "resumed"] {
        line.clear();
        reader.read_line(&mut line).expect("read activity event");
        let activity: Value = serde_json::from_str(line.trim()).expect("parse activity event");
        assert_eq!(activity["event"], "activity");
        assert_eq!(
            activity["activity"]["className"],
            "com.example.cli.MainActivity"
        );
        assert_eq!(activity["activity"]["state"], expected_state);
    }

    stdin
        .write_all(b"{\"command\":\"stop_activity\"}\n")
        .expect("write stop command");
    stdin.flush().expect("flush stop command");
    for expected_state in ["paused", "stopped", "destroyed"] {
        line.clear();
        reader
            .read_line(&mut line)
            .expect("read stop activity event");
        let activity: Value = serde_json::from_str(line.trim()).expect("parse stop activity event");
        assert_eq!(activity["activity"]["state"], expected_state);
    }

    stdin
        .write_all(b"{\"command\":\"shutdown\"}\n")
        .expect("write shutdown command");
    stdin.flush().expect("flush shutdown command");
    drop(stdin);

    line.clear();
    reader.read_line(&mut line).expect("read stopped event");
    let stopped: Value = serde_json::from_str(line.trim()).expect("parse stopped event");
    assert_eq!(stopped, serde_json::json!({"event": "stopped"}));
    assert!(child.wait().expect("wait for runtime session").success());
}

#[test]
fn session_reports_inspection_failure_before_starting() {
    let directory = TempDir::new();
    let missing = directory.join("missing.apk");
    let missing_text = missing.to_str().expect("utf-8 path");

    let output = run(&["session", missing_text]);

    assert_eq!(output.status.code(), Some(1));
    let event = parse_json(&output);
    assert_eq!(event["event"], "error");
    assert_eq!(event["error"]["code"], "package_not_found");
}

#[test]
fn session_reads_and_writes_clipboard_per_session() {
    let directory = TempDir::new();
    let path = write_cli_apk(&directory);
    let path_text = path.to_str().expect("utf-8 path");

    let mut child = runtime()
        .args(["session", path_text])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn runtime session");
    let stdout = child.stdout.take().expect("session stdout");
    let mut reader = BufReader::new(stdout);
    let mut line = String::new();
    reader.read_line(&mut line).expect("read ready event");

    let mut stdin = child.stdin.take().expect("session stdin");
    stdin
        .write_all(
            br#"{"command":"clipboard","requestId":"clipboard-empty-read","clipboard":{"operation":"read","text":null}}
"#,
        )
        .expect("write empty clipboard read command");
    stdin.flush().expect("flush empty clipboard read command");
    line.clear();
    reader
        .read_line(&mut line)
        .expect("read empty clipboard event");
    let empty_event: Value =
        serde_json::from_str(line.trim()).expect("parse empty clipboard event");
    assert_eq!(empty_event["event"], "clipboard");
    assert_eq!(empty_event["clipboard"]["text"], Value::Null);

    stdin
        .write_all(
            br#"{"command":"clipboard","requestId":"clipboard-write","clipboard":{"operation":"write","text":"hello from first"}}
"#,
        )
        .expect("write clipboard command");
    stdin.flush().expect("flush clipboard command");
    line.clear();
    reader
        .read_line(&mut line)
        .expect("read clipboard write event");
    let write_event: Value =
        serde_json::from_str(line.trim()).expect("parse clipboard write event");
    assert_eq!(write_event["event"], "clipboard");
    assert_eq!(write_event["requestId"], "clipboard-write");
    assert_eq!(write_event["clipboard"]["operation"], "write");
    assert_eq!(write_event["clipboard"]["text"], "hello from first");

    stdin
        .write_all(
            br#"{"command":"clipboard","requestId":"clipboard-read","clipboard":{"operation":"read","text":null}}
"#,
        )
        .expect("write clipboard read command");
    stdin.flush().expect("flush clipboard read command");
    line.clear();
    reader
        .read_line(&mut line)
        .expect("read clipboard read event");
    let read_event: Value = serde_json::from_str(line.trim()).expect("parse clipboard read event");
    assert_eq!(read_event["event"], "clipboard");
    assert_eq!(read_event["requestId"], "clipboard-read");
    assert_eq!(read_event["clipboard"]["operation"], "read");
    assert_eq!(read_event["clipboard"]["text"], "hello from first");

    stdin
        .write_all(b"{\"command\":\"shutdown\"}\n")
        .expect("write shutdown command");
    stdin.flush().expect("flush shutdown command");
    drop(stdin);
    line.clear();
    reader.read_line(&mut line).expect("read destroyed event");
    let destroyed: Value = serde_json::from_str(line.trim()).expect("parse destroyed event");
    assert_eq!(destroyed["event"], "activity");
    assert_eq!(destroyed["activity"]["state"], "destroyed");
    line.clear();
    reader.read_line(&mut line).expect("read stopped event");
    assert_eq!(
        serde_json::from_str::<Value>(line.trim()).unwrap()["event"],
        "stopped"
    );
    assert!(child.wait().expect("wait for runtime session").success());
}

#[test]
fn session_reads_and_writes_scoped_storage() {
    let directory = TempDir::new();
    let path = write_cli_apk(&directory);
    let path_text = path.to_str().expect("utf-8 path");
    let storage_root = directory.join("app-data");
    let storage_root_text = storage_root.to_str().expect("utf-8 storage path");

    let mut child = runtime()
        .args(["session", path_text, "--storage-root", storage_root_text])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn runtime session");
    let stdout = child.stdout.take().expect("session stdout");
    let mut reader = BufReader::new(stdout);
    let mut line = String::new();
    reader.read_line(&mut line).expect("read ready event");
    let mut stdin = child.stdin.take().expect("session stdin");

    stdin
        .write_all(
            br#"{"command":"storage","requestId":"storage-write","storage":{"operation":"write","path":"preferences/state.txt","text":"hello storage"}}
"#,
        )
        .expect("write storage command");
    stdin.flush().expect("flush storage command");
    line.clear();
    reader
        .read_line(&mut line)
        .expect("read storage write event");
    let write_event: Value = serde_json::from_str(line.trim()).expect("parse storage write event");
    assert_eq!(write_event["event"], "storage");
    assert_eq!(write_event["requestId"], "storage-write");
    assert_eq!(write_event["storage"]["operation"], "write");
    assert_eq!(write_event["storage"]["path"], "preferences/state.txt");

    stdin
        .write_all(
            br#"{"command":"storage","requestId":"storage-read","storage":{"operation":"read","path":"preferences/state.txt","text":null}}
"#,
        )
        .expect("write storage read command");
    stdin.flush().expect("flush storage read command");
    line.clear();
    reader
        .read_line(&mut line)
        .expect("read storage read event");
    let read_event: Value = serde_json::from_str(line.trim()).expect("parse storage read event");
    assert_eq!(read_event["event"], "storage");
    assert_eq!(read_event["storage"]["text"], "hello storage");

    stdin
        .write_all(
            br#"{"command":"storage","requestId":"storage-traversal","storage":{"operation":"write","path":"../escape.txt","text":"blocked"}}
"#,
        )
        .expect("write traversal command");
    stdin.flush().expect("flush traversal command");
    line.clear();
    reader.read_line(&mut line).expect("read traversal error");
    let traversal: Value = serde_json::from_str(line.trim()).expect("parse traversal error");
    assert_eq!(traversal["event"], "error");
    assert_eq!(traversal["error"]["code"], "storage_path_traversal");

    stdin
        .write_all(b"{\"command\":\"shutdown\"}\n")
        .expect("write shutdown command");
    stdin.flush().expect("flush shutdown command");
    drop(stdin);
    line.clear();
    reader.read_line(&mut line).expect("read destroyed event");
    line.clear();
    reader.read_line(&mut line).expect("read stopped event");
    assert_eq!(
        serde_json::from_str::<Value>(line.trim()).unwrap()["event"],
        "stopped"
    );
    assert!(child.wait().expect("wait for runtime session").success());
}
