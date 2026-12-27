mod support;

use serde_json::Value;
use std::io::Write;
use std::process::{Command, Stdio};
use support::program::{Method, dex};
use support::{Attr, Element, TempDir, build_axml, manifest_element, write_zip};

fn u64_at(bytes: &mut [u8], at: usize, n: u64) {
    bytes[at..at + 8].copy_from_slice(&n.to_le_bytes());
}

// One Android ELF64 export. All addresses refer to file-backed segments.
fn library(op: u32) -> Vec<u8> {
    let mut bytes = vec![0u8; 1216];
    bytes[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
    bytes[16] = 3;
    bytes[18] = 183;
    bytes[20] = 1;
    u64_at(&mut bytes, 32, 64);
    u64_at(&mut bytes, 40, 832);
    bytes[52] = 64;
    bytes[54] = 56;
    bytes[56] = 3;
    bytes[58] = 64;
    bytes[60] = 6;
    for (i, (kind, flags, start, len)) in [(1, 4, 0, 816), (1, 5, 816, 8), (2, 4, 688, 96)]
        .into_iter()
        .enumerate()
    {
        let at = 64 + i * 56;
        bytes[at] = kind;
        bytes[at + 4] = flags;
        for (field, n) in [
            (8, start),
            (16, if i == 1 { start + 4096 } else { start }),
            (24, start),
            (32, len),
            (40, len),
            (48, if i < 2 { 4096 } else { 8 }),
        ] {
            u64_at(&mut bytes, at + field, n);
        }
    }
    for (i, (kind, flags, offset, len, link, stride)) in [
        (3, 2, 576, 64, 0, 0),
        (11, 2, 640, 48, 1, 24),
        (6, 2, 688, 96, 1, 16),
        (1, 6, 816, 8, 0, 0),
        (5, 2, 784, 20, 2, 4),
    ]
    .into_iter()
    .enumerate()
    {
        let at = 896 + i * 64;
        bytes[at + 4] = kind;
        bytes[at + 8] = flags;
        bytes[at + 40] = link;
        bytes[at + 56] = stride;
        for (field, n) in [
            (16, if i == 3 { offset + 4096 } else { offset }),
            (24, offset),
            (32, len),
        ] {
            u64_at(&mut bytes, at + field, n);
        }
    }
    let name = b"Java_example_Main_calc";
    bytes[577..577 + name.len()].copy_from_slice(name);
    bytes[664] = 1;
    bytes[668] = 0x12;
    bytes[670] = 4;
    u64_at(&mut bytes, 672, 4096 + 816);
    u64_at(&mut bytes, 680, 8);
    for (i, (tag, value)) in [(6, 640), (11, 24), (5, 576), (10, 64), (4, 784)]
        .into_iter()
        .enumerate()
    {
        let at = 688 + i * 16;
        bytes[at] = tag;
        u64_at(&mut bytes, at + 8, value);
    }
    // One SysV bucket pointing at symbol 1, followed by two chain terminators.
    bytes[784] = 1;
    bytes[788] = 2;
    bytes[792] = 1;
    bytes[816..820].copy_from_slice(&op.to_le_bytes());
    bytes[820..824].copy_from_slice(&0xd65f03c0u32.to_le_bytes());
    bytes
}

fn launch(so: &[u8], native_flags: u32, range: bool, report: bool) -> Vec<Value> {
    run(so, native_flags, range, report, 5, false)
}

fn run(
    so: &[u8],
    native_flags: u32,
    range: bool,
    report: bool,
    target: u16,
    critical: bool,
) -> Vec<Value> {
    let dir = TempDir::new();
    let path = dir.join("counter.apk");
    let manifest = build_axml(
        &[
            manifest_element("example", None, None),
            Element::at_depth("application", vec![], 1),
            Element::at_depth(
                "activity",
                vec![Attr::android_string("name", support::ATTR_NAME, ".Main")],
                2,
            ),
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
    let mut instructions = vec![0x3012, 0x5112]; // 3 and 5
    instructions.extend(if range {
        [0x0277, target, 0]
    } else {
        [0x2071, target, 0x10]
    });
    instructions.extend([
        0x000a, 0x1071, 1, 0, 0x000c, 0x1071, 2, 0, 0x000c, 0x206e, 3, 2, 0xe,
    ]);
    let mut bytes = dex(
        &[
            "Lexample/Main;",
            "Ljava/lang/System;",
            "Ljava/lang/Integer;",
            "Lcom/droidnest/runtime/ViewFactory;",
            "Landroid/app/Activity;",
            "Landroid/os/Bundle;",
            "Ljava/lang/String;",
            "Landroid/view/View;",
            "V",
            "I",
            "Lexample/Child;",
            "Lexample/Other;",
            if critical {
                "Ldalvik/annotation/optimization/CriticalNative;"
            } else {
                "Lexample/Plain;"
            },
        ],
        &["arithmetic"],
        &[
            method(1, "loadLibrary", &[6], 8, 9, 0, &[]),
            method(2, "toString", &[9], 6, 9, 0, &[]),
            method(3, "text", &[6], 7, 9, 0, &[]),
            method(4, "setContentView", &[7], 8, 1, 0, &[]),
            method(
                0,
                "<clinit>",
                &[],
                8,
                8,
                1,
                &[0x001a, 13, 0x1071, 0, 0, 0xe],
            ),
            method(0, "calc", &[9, 9], 9, native_flags, 0, &[]),
            method(0, "onCreate", &[5], 8, 1, 4, &instructions),
            method(10, "calc", &[9, 9], 9, 9, 0, &[]), // inherited reference
            method(10, "marker", &[], 8, 9, 0, &[0xe]),
            method(11, "unbound", &[9, 9], 9, 0x109, 0, &[]),
            method(
                0,
                "helper",
                &[9, 9],
                9,
                9,
                2,
                &[0x2071, 9, 0x10, 0x000a, 0x000f],
            ),
            method(0, "missing", &[9, 9], 9, 9, 0, &[]),
            method(11, "fromString", &[6], 9, 0x109, 0, &[]),
            method(
                0,
                "viaString",
                &[9, 9],
                9,
                9,
                2,
                &[0x001a, 13, 0x1071, 12, 0, 0x000a, 0x000f],
            ),
        ],
    );
    let defs = u32::from_le_bytes(bytes[100..104].try_into().unwrap()) as usize;
    bytes[defs + 40..defs + 44].copy_from_slice(&0u32.to_le_bytes());
    write_zip(
        &path,
        &[
            ("AndroidManifest.xml", &manifest),
            ("classes.dex", &bytes),
            ("lib/arm64-v8a/libarithmetic.so", so),
        ],
        true,
    );
    let mut command = Command::new(env!("CARGO_BIN_EXE_droidnest-runtime"));
    command.arg("session").arg(&path);
    if report {
        command.arg("--native-report");
    }
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"{\"command\":\"start_activity\"}\n{\"command\":\"shutdown\"}\n")
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|s| serde_json::from_str(s).unwrap())
        .collect()
}

#[test]
fn same_dex_uses_the_actual_library_and_preserves_parameter_order() {
    for (instruction, expected) in [(0x0b030040, "8"), (0x4b030040, "-2"), (0x1b037c40, "15")] {
        for range in [true, false] {
            let events = launch(&library(instruction), 0x109, range, range);
            assert_eq!(events[2]["view"]["text"], expected, "{events:?}");
            assert_eq!(events[2]["interpretedJniCalls"], 1);
            assert_eq!(events[4]["activity"]["state"], "resumed");
        }
    }
}

fn blocked(events: &[Value]) {
    assert_eq!(events.len(), 3, "{events:?}");
    assert_eq!(events[1]["error"]["code"], "native_library_unsupported");
    assert_eq!(events[2]["event"], "stopped");
}

#[test]
fn invalid_or_non_leaf_libraries_cannot_launch_an_activity() {
    let valid = library(0x0b030040);
    for (at, value) in [
        (18, 62),              // wrong machine
        (64 + 56 + 4, 7),      // writable executable segment
        (64 + 56 + 8, 1),      // text mapping mismatch
        (896 + 3 * 64 + 8, 4), // not allocated
        (688, 12),             // DT_INIT
        (688, 1),              // DT_NEEDED
        (577, b'X'),           // wrong export
        (668, 0x22),           // weak export
        (680, 0),              // missing function size
        (820, 0),              // missing return
    ] {
        let mut so = valid.clone();
        so[at] = value;
        blocked(&launch(&so, 0x109, false, true));
    }
    blocked(&launch(&valid, 0x101, false, false));
    blocked(&launch(&library(0xb9400040), 0x109, true, true));
}

#[test]
fn load_segments_and_dynamic_lookup_must_agree_with_sections() {
    let valid = library(0x0b030040);
    for (at, n) in [(752, 0), (792, 0), (64 + 56 + 48, 3), (64 + 56 + 48, 8192)] {
        let mut so = valid.clone();
        u64_at(&mut so, at, n);
        blocked(&launch(&so, 0x109, false, false));
    }
    let mut overlap = valid;
    for at in [64 + 56 + 16, 896 + 3 * 64 + 16, 672] {
        u64_at(&mut overlap, at, 816);
    }
    blocked(&launch(&overlap, 0x109, false, true));
}

#[test]
fn inherited_static_native_is_resolved_on_the_declaration() {
    let events = run(&library(0x4b030040), 0x109, true, false, 7, false);
    assert_eq!(events[2]["view"]["text"], "-2", "{events:?}");
}

#[test]
fn missing_and_unbound_methods_do_not_fabricate_a_result_or_a_lifecycle() {
    for target in [9, 10, 11, 13] {
        let events = run(&library(0x0b030040), 0x109, true, false, target, false);
        assert_eq!(
            events[1]["error"]["code"], "unsupported_method",
            "{events:?}"
        );
        assert_eq!(events[2]["event"], "stopped");
    }
}

#[test]
fn reject_dex_with_a_critical_native_abi_marker() {
    blocked(&run(&library(0x0b030040), 0x109, true, true, 5, true));
}

#[test]
fn first_click_initializes_the_actual_declaring_class_using_the_original_archive() {
    use droidnest_runtime::{ActivitySession, BasicView, SessionApk};
    let directory = TempDir::new();
    let apk = directory.join("delayed.apk");
    let manifest = build_axml(
        &[
            manifest_element("example", None, None),
            Element::at_depth("application", vec![], 1),
            Element::at_depth(
                "activity",
                vec![Attr::android_string("name", support::ATTR_NAME, ".Screen")],
                2,
            ),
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
    let mut code = support::program::with_metadata(
        &[
            "Lexample/Main;",
            "Lexample/Child;",
            "Lexample/Screen;",
            "Landroid/app/Activity;",
            "Landroid/widget/Button;",
            "Landroid/view/View;",
            "Landroid/view/View$OnClickListener;",
            "Ljava/lang/String;",
            "Landroid/os/Bundle;",
            "Ljava/lang/System;",
            "Ljava/lang/Integer;",
            "Ljava/lang/CharSequence;",
            "I",
            "V",
        ],
        &["arithmetic"],
        &[
            method(9, "loadLibrary", &[7], 13, 9, 0, &[]),
            method(4, "setOnClickListener", &[6], 13, 1, 0, &[]),
            method(3, "setContentView", &[5], 13, 1, 0, &[]),
            method(4, "setText", &[11], 13, 1, 0, &[]),
            method(10, "toString", &[12], 7, 9, 0, &[]),
            method(0, "calc", &[12, 12], 12, 0x109, 0, &[]),
            method(
                0,
                "<clinit>",
                &[],
                13,
                8,
                1,
                &[0x001a, 14, 0x1071, 0, 0, 0xe],
            ),
            method(1, "calc", &[12, 12], 12, 9, 0, &[]),
            method(1, "<clinit>", &[], 13, 8, 0, &[0xff]),
            method(
                2,
                "onCreate",
                &[8],
                13,
                1,
                3,
                &[0x0022, 4, 0x206e, 1, 0x10, 0x206e, 2, 1, 0xe],
            ),
            method(
                2,
                "onClick",
                &[5],
                13,
                1,
                4,
                &[
                    0x3012, 0x5112, 0x2071, 7, 0x10, 0x000a, 0x1071, 4, 0, 0x000c, 0x206e, 3, 3,
                    0xe,
                ],
            ),
        ],
        &[(2, 6)],
        &[],
    );
    let defs = u32::from_le_bytes(code[100..104].try_into().unwrap()) as usize;
    code[defs + 40..defs + 44].copy_from_slice(&0u32.to_le_bytes());
    write_zip(
        &apk,
        &[
            ("AndroidManifest.xml", &manifest),
            ("classes.dex", &code),
            ("lib/arm64-v8a/libarithmetic.so", &library(0x4b030040)),
        ],
        true,
    );
    let mut package = SessionApk::open(&apk, false).unwrap();
    let (mut session, _, launch) =
        ActivitySession::start_with_probe(&package.activity, &mut package.native_probe).unwrap();
    let BasicView::Button {
        target_id: Some(id),
        ..
    } = launch.root_view
    else {
        panic!("missing button")
    };
    assert_eq!(session.interpreted_jni_calls(), None);
    std::fs::rename(&apk, directory.join("original.apk")).unwrap();
    std::fs::write(&apk, b"not an APK").unwrap();
    for _ in 0..2 {
        assert_eq!(
            session.click(id).unwrap(),
            Some(BasicView::Button {
                text: "-2".into(),
                target_id: Some(id)
            })
        );
        assert_eq!(session.interpreted_jni_calls(), Some(1));
    }
}

#[test]
fn private_native_static_is_not_inherited() {
    let so = library(0x0b030040);
    assert_eq!(
        run(&so, 0x10a, true, false, 5, false)[2]["view"]["text"],
        "8"
    );
    let events = run(&so, 0x10a, true, false, 7, false);
    assert_eq!(events[1]["error"]["code"], "unsupported_method");
    assert_eq!(events.len(), 3);
}
