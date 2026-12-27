mod support;

use serde_json::Value;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use support::program::{Method, dex};
use support::{Attr, Element, TempDir, build_axml, manifest_element, write_zip};

fn run(path: &Path, report: bool) -> Value {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_droidnest-runtime"));
    cmd.arg("session").arg(path);
    if report {
        cmd.arg("--native-report");
    }
    let mut process = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = process.stdin.take().unwrap();
    for command in ["start_activity", "start_activity", "shutdown"] {
        writeln!(input, "{}", serde_json::json!({"command":command})).unwrap();
    }
    drop(input);
    let output = process.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    let events: Vec<Value> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(events.len(), 4);
    assert_eq!(events[0]["event"], "ready");
    assert_eq!(events[1]["event"], "error");
    if events[1]["error"]["code"] != "native_library_unsupported" {
        assert_eq!(
            events[1]["error"]["startup"]["cause"],
            "native_library_unsupported"
        );
    }
    assert_eq!(events[1], events[2]);
    assert_eq!(events[3]["event"], "stopped");
    let error: droidnest_runtime::protocol::RuntimeSessionEvent =
        serde_json::from_value(events[1].clone()).unwrap();
    assert_eq!(serde_json::to_value(error).unwrap(), events[1]);
    events[1]["error"].clone()
}

fn fixture(dir: &TempDir, library: &str, entries: &[(&str, &[u8])]) -> std::path::PathBuf {
    fixture_at(dir, library, entries, false)
}

fn fixture_at(
    dir: &TempDir,
    library: &str,
    entries: &[(&str, &[u8])],
    in_activity: bool,
) -> std::path::PathBuf {
    let path = dir.join("jni.apk");
    let load: &[u16] = &[0x001a, 8, 0x1071, 1, 0, 0xe];
    let name = |value| Attr::android_string("name", support::ATTR_NAME, value);
    let xml = build_axml(
        &[
            manifest_element("test", None, None),
            Element::at_depth("application", vec![name(".Boot")], 1),
            Element::at_depth("activity", vec![name(".Main")], 2),
        ],
        true,
    );
    let method = |owner, name, params, result, flags, registers, body| Method {
        owner,
        name,
        params,
        result,
        flags,
        registers,
        body,
    };
    let mut bytes = dex(
        &[
            "Ltest/Boot;",
            "Ltest/Main;",
            "Landroid/app/Application;",
            "Ljava/lang/System;",
            "V",
            "Ljava/lang/String;",
            "I",
            "Landroid/os/Bundle;",
        ],
        &[library],
        &[
            method(2, "<init>", &[], 4, 1, 0, &[]),
            method(3, "loadLibrary", &[5], 4, 9, 0, &[]),
            method(0, "<init>", &[], 4, 1, 1, &[0x1070, 0, 0, 0xe]),
            method(
                0,
                "onCreate",
                &[],
                4,
                1,
                2,
                if in_activity { &[0xe] } else { load },
            ),
            method(0, "hi_there", &[5], 6, 0x109, 0, &[]),
            method(0, "hi_there", &[6], 6, 0x109, 0, &[]),
            method(
                1,
                "onCreate",
                &[7],
                4,
                1,
                3,
                if in_activity { load } else { &[0xe] },
            ),
        ],
    );
    let base = u32::from_le_bytes(bytes[0x64..0x68].try_into().unwrap()) as usize;
    bytes[base + 8..base + 12].copy_from_slice(&2u32.to_le_bytes());
    let mut files = vec![
        ("AndroidManifest.xml", xml.as_slice()),
        ("classes.dex", bytes.as_slice()),
    ];
    files.extend_from_slice(entries);
    write_zip(&path, &files, true);
    path
}

// Minimal ELF64 metadata, no executable instructions. The undefined short
// name and the hidden overload must not be treated as usable exports.
fn elf_sample() -> Vec<u8> {
    let names = [
        "liblog.so",
        "JNI_OnLoad",
        "Java_test_Boot_hi_1there",
        "Java_test_Boot_hi_1there__I",
        "Java_test_Boot_hi_1there__Ljava_lang_String_2",
    ];
    let mut strings = vec![0];
    let offsets = names.map(|n| {
        let pos = strings.len();
        strings.extend_from_slice(n.as_bytes());
        strings.push(0);
        pos
    });
    let mut elf = vec![0u8; 1024];
    elf[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
    elf[16] = 3;
    elf[18] = 62;
    elf[20] = 1;
    elf[40] = 64;
    elf[52] = 64;
    elf[58] = 64;
    elf[60] = 5;
    elf[384..384 + strings.len()].copy_from_slice(&strings);
    let mut section = |index: usize, kind: u8, offset: u64, size: u64, link: u8, stride: u8| {
        let start = 64 + 64 * index;
        elf[start + 4] = kind;
        elf[start + 24..start + 32].copy_from_slice(&offset.to_le_bytes());
        elf[start + 32..start + 40].copy_from_slice(&size.to_le_bytes());
        elf[start + 40] = link;
        elf[start + 56] = stride;
    };
    section(1, 3, 384, strings.len() as u64, 0, 0);
    section(2, 11, 640, 5 * 24, 1, 24);
    section(3, 6, 800, 32, 1, 16);
    section(4, 1, 900, 16, 0, 0);
    elf[64 + 64 * 4 + 8] = 6;
    elf[800] = 1;
    elf[808] = offsets[0] as u8;
    for (i, &name) in offsets.iter().enumerate().skip(1) {
        let at = 640 + i * 24;
        elf[at] = name as u8;
        elf[at + 4] = 0x12;
        elf[at + 5] = if i == 3 { 2 } else { 0 };
        elf[at + 6] = if i == 2 { 0 } else { 4 };
    }
    elf
}

#[test]
fn native_report_is_opt_in_and_only_matches_defined_visible_exports() {
    let dir = TempDir::new();
    let elf = elf_sample();
    let path = fixture(
        &dir,
        "demo",
        &[
            ("lib/x86_64/libdemo.so", &elf),
            ("lib/x86_64/libother.so", b"garbage"),
            ("lib/x86_64/nested/libdemo.so", &elf),
        ],
    );
    assert!(run(&path, false).get("nativeReport").is_none());
    let error = run(&path, true);
    let report = &error["nativeReport"];
    assert_eq!(report["status"], "present", "{report}");
    assert_eq!(report["classDescriptor"], "Ltest/Boot;");
    assert_eq!(report["declaredNativeMethods"], 2);
    assert_eq!(report["variants"].as_array().unwrap().len(), 1);
    let variant = &report["variants"][0];
    assert_eq!(variant["status"], "inspected", "{variant}");
    assert_eq!(variant["dependencies"], serde_json::json!(["liblog.so"]));
    assert_eq!(variant["jniOnLoad"], true);
    assert_eq!(variant["jniExports"], 1);
    assert_eq!(
        variant["matches"],
        serde_json::json!([{"method":"hi_there","descriptor":"(Ljava/lang/String;)I","symbol":"Java_test_Boot_hi_1there__Ljava_lang_String_2"}])
    );
}

#[test]
fn invalid_wrong_abi_and_missing_libraries_preserve_the_startup_rejection() {
    let dir = TempDir::new();
    let path = fixture(
        &dir,
        "demo",
        &[
            ("lib/x86/libdemo.so", &elf_sample()),
            ("lib/x86_64/libdemo.so", b"bad"),
        ],
    );
    let result = run(&path, true);
    let variants = result["nativeReport"]["variants"].as_array().unwrap();
    assert!(
        variants
            .iter()
            .any(|v| v["abi"] == "x86" && v["status"] == "abi_mismatch")
    );
    assert!(
        variants
            .iter()
            .any(|v| v["abi"] == "x86_64" && v["status"] == "invalid_elf")
    );
    let path = fixture(&dir, "missing", &[]);
    assert_eq!(run(&path, true)["nativeReport"]["status"], "not_packaged");
    let path = fixture(&dir, "../demo", &[]);
    assert!(run(&path, true).get("nativeReport").is_none());
}

#[test]
#[ignore = "requires Airhand 1.0.3 in DROIDNEST_AIRHAND_APK"]
fn airhand_jni_init_is_present_for_both_abis_but_never_loaded() {
    let path = std::env::var_os("DROIDNEST_AIRHAND_APK").unwrap();
    let result = run(Path::new(&path), true);
    let variants = result["nativeReport"]["variants"].as_array().unwrap();
    assert_eq!(variants.len(), 2);
    for item in variants {
        assert_eq!(item["status"], "inspected", "{item}");
        assert!(
            item["matches"]
                .as_array()
                .unwrap()
                .iter()
                .any(|m| m["method"] == "init"
                    && m["descriptor"] == "(Ljava/lang/String;)V"
                    && m["symbol"] == "Java_app_airhand_android_core_Native_init")
        );
        assert!(
            item["dependencies"]
                .as_array()
                .unwrap()
                .iter()
                .any(|s| s == "liblog.so")
        );
    }
}

#[test]
fn malformed_or_unavailable_tables_are_diagnosed_without_claiming_a_binding() {
    let dir = TempDir::new();
    for (offset, value, expected) in [
        (40, 0, "metadata_unavailable"),      // no section table
        (64 + 2 * 64 + 40, 9, "invalid_elf"), // missing dynsym string table
        (808, 255, "invalid_elf"),            // dependency outside string table
        (816, 10, "invalid_elf"),             // missing DT_NULL
        (64 + 2 * 64 + 56, 0, "invalid_elf"), // missing symbol entry stride
    ] {
        let mut elf = elf_sample();
        elf[offset] = value;
        let apk = fixture(&dir, "demo", &[("lib/x86_64/libdemo.so", &elf)]);
        let error = run(&apk, true);
        let variant = &error["nativeReport"]["variants"][0];
        assert_eq!(variant["status"], expected, "at {offset}: {variant}");
        assert!(variant.get("matches").is_none());
    }
}

#[test]
fn report_limits_the_number_of_packaged_variants() {
    let dir = TempDir::new();
    let names = (0..9)
        .map(|n| format!("lib/abi{n}/libdemo.so"))
        .collect::<Vec<_>>();
    let entries = names
        .iter()
        .map(|name| (name.as_str(), &b"bad"[..]))
        .collect::<Vec<_>>();
    let path = fixture(&dir, "demo", &entries);
    assert_eq!(run(&path, true)["nativeReport"]["status"], "limit_exceeded");
}

#[test]
fn native_request_from_activity_uses_the_actual_caller_without_a_startup_envelope() {
    let dir = TempDir::new();
    let path = fixture_at(
        &dir,
        "demo",
        &[("lib/x86_64/libdemo.so", &elf_sample())],
        true,
    );
    let error = run(&path, true);
    assert_eq!(error["code"], "native_library_unsupported");
    assert!(error.get("startup").is_none());
    assert_eq!(error["nativeReport"]["classDescriptor"], "Ltest/Main;");
    assert_eq!(error["nativeReport"]["declaredNativeMethods"], 0);
    assert_eq!(
        error["nativeReport"]["variants"][0]["matches"],
        serde_json::json!([])
    );
}

#[test]
fn native_probe_keeps_the_package_opened_before_ready() {
    use std::io::{BufRead, BufReader};
    let dir = TempDir::new();
    let first = fixture(&dir, "demo", &[("lib/x86_64/libdemo.so", &elf_sample())]);
    let mut child = Command::new(env!("CARGO_BIN_EXE_droidnest-runtime"))
        .arg("session")
        .arg(&first)
        .arg("--native-report")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    out.read_line(&mut line).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&line).unwrap()["event"],
        "ready"
    );
    std::fs::rename(&first, dir.join("held.apk")).unwrap();
    fixture(&dir, "demo", &[]);
    let mut input = child.stdin.take().unwrap();
    writeln!(input, "{}", serde_json::json!({"command":"start_activity"})).unwrap();
    drop(input);
    line.clear();
    out.read_line(&mut line).unwrap();
    assert!(child.wait().unwrap().success());
    let event: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(event["error"]["nativeReport"]["status"], "present");
}

#[test]
fn cxx_runtime_names_are_valid_but_paths_remain_private() {
    let dir = TempDir::new();
    let path = fixture(
        &dir,
        "c++_shared",
        &[("lib/x86_64/libc++_shared.so", &elf_sample())],
    );
    assert_eq!(run(&path, true)["nativeReport"]["status"], "present");
}

#[test]
fn truncated_code_cannot_supply_a_jni_export() {
    let dir = TempDir::new();
    let path = fixture(
        &dir,
        "demo",
        &[("lib/x86_64/libdemo.so", &elf_sample()[..899])],
    );
    let event = run(&path, true);
    assert_eq!(
        event["nativeReport"]["variants"][0]["status"],
        "invalid_elf"
    );
}

#[test]
fn gnu_non_default_versions_do_not_resolve_by_unversioned_name() {
    let mut elf = elf_sample();
    elf.extend_from_within(64..384);
    elf[40..48].copy_from_slice(&1024u64.to_le_bytes());
    elf[60] = 6;
    let at = elf.len();
    elf.resize(at + 64, 0);
    elf[at + 4..at + 8].copy_from_slice(&0x6fffffffu32.to_le_bytes());
    elf[at + 24..at + 32].copy_from_slice(&940u64.to_le_bytes());
    elf[at + 32] = 10;
    elf[at + 40] = 2;
    elf[at + 56] = 2;
    elf[942] = 1; // JNI_OnLoad has the global version.
    elf[948..950].copy_from_slice(&0x8002u16.to_le_bytes());
    let dir = TempDir::new();
    let path = fixture(&dir, "demo", &[("lib/x86_64/libdemo.so", &elf)]);
    let result = run(&path, true);
    let variant = &result["nativeReport"]["variants"][0];
    assert_eq!(variant["jniOnLoad"], true);
    assert_eq!(variant["jniExports"], 0);
    assert_eq!(variant["matches"], serde_json::json!([]));
}

#[test]
fn overlong_class_descriptors_are_not_mirrored_into_reports() {
    use droidnest_runtime::{InterpreterError, SessionApk, launch_apk};
    let dir = TempDir::new();
    let path = fixture(&dir, "demo", &[]);
    let mut package = SessionApk::open(&path, true).unwrap();
    let mut error = launch_apk(&package.activity).unwrap_err();
    let InterpreterError::Startup(ref mut failure) = error else {
        panic!("expected Application failure")
    };
    let name = format!("Ltest/{};", "X".repeat(1025));
    package.activity.dex.classes[0].descriptor = name.clone();
    failure.method = Some(format!("{name}->onCreate"));
    assert!(
        package
            .native_probe
            .unwrap()
            .for_failure(&package.activity.dex, &error)
            .is_none()
    );
}

#[test]
fn executable_bytes_outside_the_loaded_image_are_not_jni_exports() {
    let mut elf = elf_sample();
    elf[64 + 4 * 64 + 8] = 4; // SHF_EXECINSTR without SHF_ALLOC
    let dir = TempDir::new();
    let path = fixture(&dir, "demo", &[("lib/x86_64/libdemo.so", &elf)]);
    let result = run(&path, true);
    let variant = &result["nativeReport"]["variants"][0];
    assert_eq!(variant["jniOnLoad"], false);
    assert_eq!(variant["jniExports"], 0);
    assert_eq!(variant["matches"], serde_json::json!([]));
}
