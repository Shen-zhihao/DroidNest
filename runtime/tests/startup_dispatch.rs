mod support;

use droidnest_runtime::{
    ApplicationFailure, DexError, DexFile, DexMethod, InterpreterError, LoadedActivity, launch_apk,
};
use support::program::{Method, with_metadata};

fn offset(bytes: &[u8], at: usize) -> usize {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize
}

fn write_offset(bytes: &mut [u8], at: usize, value: usize) {
    bytes[at..at + 4].copy_from_slice(&(value as u32).to_le_bytes());
}

fn fixture(boot: &[u16]) -> Vec<u8> {
    let types = [
        "Ltest/Boot;",
        "Ltest/Base;",
        "Ltest/Main;",
        "V",
        "Ljava/lang/String;",
        "Landroid/content/Context;",
        "Landroid/app/Application;",
        "Landroid/app/Activity;",
        "Landroid/os/Bundle;",
        "Ljava/lang/System;",
        "Z",
        "I",
        "Landroid/content/Intent;",
        "Ljava/lang/Class;",
        "Ljava/lang/Object;",
        "Landroid/content/ContextWrapper;",
        "Ltest/Gate;",
        "Landroid/content/SharedPreferences;",
    ];
    let method = |owner, name, params, result, flags, registers, body| Method {
        owner,
        name,
        params,
        result,
        flags,
        registers,
        body,
    };
    let mut dex = with_metadata(
        &types,
        &["required"],
        &[
            method(0, "<init>", &[], 3, 1, 1, &[0x1070, 1, 0, 0xe]),
            method(
                1,
                "<init>",
                &[],
                3,
                1,
                2,
                &[0x1070, 2, 1, 0x1012, 0x105c, 3, 0xe],
            ),
            method(6, "<init>", &[], 3, 1, 0, &[]),
            method(0, "onCreate", &[], 3, 1, 3, boot),
            method(5, "getPackageName", &[], 4, 1, 0, &[]),
            method(
                0,
                "getPackageName",
                &[],
                4,
                1,
                2,
                &[0x001a, 18, 0x1071, 11, 0, 0x0011],
            ),
            method(1, "prepare", &[], 3, 1, 1, &[0xe]),
            method(0, "prepare", &[], 3, 1, 1, &[0xe]),
            method(0, "<clinit>", &[], 3, 8, 1, &[0xe]),
            method(1, "<clinit>", &[], 3, 8, 1, &[0xe]),
            method(0, "touch", &[], 3, 9, 0, &[0xe]),
            method(9, "loadLibrary", &[4], 3, 9, 0, &[]),
            method(2, "onCreate", &[8], 3, 1, 4, &[0xe]),
            method(4, "equals", &[14], 10, 1, 0, &[]),
            method(12, "<init>", &[5, 13], 3, 1, 0, &[]),
            method(7, "startActivity", &[12], 3, 1, 0, &[]),
            method(7, "getApplication", &[], 6, 1, 0, &[]),
            method(1, "getSharedPreferences", &[4, 11], 17, 1, 0, &[]),
            method(
                16,
                "<clinit>",
                &[],
                3,
                8,
                1,
                &[0x001a, 18, 0x1071, 11, 0, 0xe],
            ),
            method(16, "touch", &[], 3, 9, 0, &[0xe]),
        ],
        &[],
        &[
            (0, 0, "instance", Some(9)),
            (1, 10, "enabled", Some(9)),
            (0, 10, "enabled", None),
            (1, 10, "ready", Some(1)),
            (0, 10, "ready", None),
            (1, 11, "count", Some(9)),
            (16, 10, "loaded", Some(9)),
        ],
    );
    let defs = offset(&dex, 0x64);
    for (i, parent) in [1, 6, 7].into_iter().enumerate() {
        write_offset(&mut dex, defs + i * 32 + 8, parent);
    }
    // Base.enabled = true, Base.count = -7 in the encoded_array_item.
    let values = dex.len();
    dex.extend_from_slice(&[2, 0x3f, 0x04, 0xf9]);
    write_offset(&mut dex, defs + 32 + 28, values);
    let size = dex.len();
    write_offset(&mut dex, 0x20, size);
    let data = offset(&dex, 0x6c);
    write_offset(&mut dex, 0x68, size - data);
    dex
}

fn launch(boot: &[u16]) -> LoadedActivity {
    let dex = DexFile::parse(&fixture(boot)).unwrap();
    LoadedActivity {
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

fn method(loaded: &mut LoadedActivity, index: u32) -> &mut DexMethod {
    loaded
        .dex
        .classes
        .iter_mut()
        .flat_map(|class| &mut class.methods)
        .find(|method| method.method_index == index)
        .unwrap()
}

fn failure(loaded: &LoadedActivity) -> Box<ApplicationFailure> {
    let Err(InterpreterError::Startup(error)) = launch_apk(loaded) else {
        panic!("expected startup rejection")
    };
    error
}

#[test]
fn native_override_cannot_fall_through_to_base_implementation() {
    let mut loaded = launch(&[0x106e, 6, 2, 0xe]);
    let child = method(&mut loaded, 7);
    child.access_flags |= 0x100;
    child.code = None;
    let error = failure(&loaded);
    assert_eq!(error.operation, "Ltest/Boot;->prepare");
    assert_eq!(error.cause, "unsupported_method");
    assert_eq!(error.program_counter, Some(0));
}

#[test]
fn guest_context_override_precedes_the_framework_bridge() {
    let mut loaded = launch(&[0x106e, 4, 2, 0xe]);
    let error = failure(&loaded);
    assert_eq!(error.method.as_deref(), Some("Ltest/Boot;->getPackageName"));
    assert_eq!(error.cause, "native_library_unsupported");
    method(&mut loaded, 5).code.as_mut().unwrap().instructions = vec![0x106f, 4, 1, 0x000c, 0x0011];
    launch_apk(&loaded).unwrap();
}

#[test]
fn static_defaults_encoded_values_and_inherited_fields_share_one_identity() {
    let loaded = launch(&[
        0x0062, 0, 0x0038, 3, 0xff, // null singleton
        0x0063, 2, 0x0039, 3, 0xff, // inherited encoded true
        0x0060, 5, 0x9112, 0x1032, 3, 0xff, // sign extension
        0x2055, 4, 0x0039, 3, 0xff, // ready set by Base constructor
        0x0012, 0x006a, 2, 0x0063, 1, 0x0038, 3, 0xff, // inherited static write
        0xe,
    ]);
    launch_apk(&loaded).unwrap();
    for body in [
        &[0x0063, 3, 0xe][..],
        &[0x2055, 1, 0xe],
        &[0x001a, 18, 0x0055, 3, 0xe],
    ] {
        assert_eq!(failure(&launch(body)).cause, "invalid_operand");
    }
}

#[test]
fn parent_calling_child_during_class_init_does_not_run_child_early() {
    let mut loaded = launch(&[0xe]);
    // Base calls Boot.touch(), then clears enabled. Boot must see false.
    method(&mut loaded, 9).code.as_mut().unwrap().instructions =
        vec![0x0071, 10, 0, 0x0012, 0x006a, 1, 0xe];
    method(&mut loaded, 8).code.as_mut().unwrap().instructions =
        vec![0x0063, 1, 0x0038, 3, 0xff, 0xe];
    launch_apk(&loaded).unwrap();
    // An early execution with encoded true would miss the actual failure here.
    method(&mut loaded, 8).code.as_mut().unwrap().instructions[2] = 0x0039;
    let error = failure(&loaded);
    assert_eq!(error.method.as_deref(), Some("Ltest/Boot;-><clinit>"));
    assert_eq!(error.program_counter, Some(4));
}

#[test]
fn null_receiver_and_invalid_entry_frame_fail_at_the_correct_location() {
    let error = failure(&launch(&[0x0012, 0x206e, 13, 0, 0xe]));
    assert_eq!(error.cause, "invalid_operand");
    assert_eq!(error.program_counter, Some(1));
    let mut loaded = launch(&[0xe]);
    method(&mut loaded, 3).code.as_mut().unwrap().registers_size = 0;
    let error = failure(&loaded);
    assert_eq!(error.method.as_deref(), Some("Ltest/Boot;->onCreate"));
    assert_eq!(
        (error.program_counter, error.opcode, error.depth),
        (None, None, None)
    );
}

#[test]
fn self_redirect_consumes_the_same_bounded_launch_budget() {
    let mut loaded = launch(&[0xe]);
    let main = method(&mut loaded, 12).code.as_mut().unwrap();
    main.instructions = vec![0x0022, 12, 0x011c, 2, 0x3070, 14, 0x120, 0x206e, 15, 2, 0xe];
    assert_eq!(launch_apk(&loaded), Err(InterpreterError::ExecutionLimit));
    let mut once = vec![0x0063, 1, 0x0038, 15, 0x0012, 0x006a, 1];
    once.extend_from_slice(&method(&mut loaded, 12).code.as_ref().unwrap().instructions);
    method(&mut loaded, 12).code.as_mut().unwrap().instructions = once;
    assert!(launch_apk(&loaded).unwrap().1.next_activity_class.is_none());
}

#[test]
fn malformed_member_owners_field_groups_and_static_values_are_rejected() {
    let original = fixture(&[0xe]);
    let defs = offset(&original, 0x64);
    let class_data = offset(&original, defs + 24);
    let values = offset(&original, defs + 32 + 28);
    for (at, byte) in [
        (offset(&original, 0x54), 1), // wrong field owner
        (offset(&original, 0x5c), 1), // wrong method owner
        (class_data + 5, 1),          // instance flags on a static field
        (values, 3),                  // more values than statics
        (values + 2, 0x64),           // truncated 4 byte int
    ] {
        let mut dex = original.clone();
        dex[at] = byte;
        assert!(
            matches!(DexFile::parse(&dex), Err(DexError::InvalidClassData)),
            "offset {at}"
        );
    }
}

#[test]
fn activity_cannot_bypass_a_native_override_or_invoke_a_null_receiver() {
    let mut loaded = launch(&[0xe]);
    let child = method(&mut loaded, 7);
    child.access_flags |= 0x100;
    child.code = None;
    method(&mut loaded, 12).code.as_mut().unwrap().instructions =
        vec![0x106e, 16, 2, 0x000c, 0x106e, 6, 0, 0xe];
    assert!(
        matches!(launch_apk(&loaded),Err(InterpreterError::UnsupportedMethod{class_name,..}) if class_name=="Ltest/Boot;")
    );
    method(&mut loaded, 12).code.as_mut().unwrap().instructions = vec![0x0012, 0x206e, 13, 0, 0xe];
    assert_eq!(launch_apk(&loaded), Err(InterpreterError::InvalidOperand));
}

#[test]
fn first_active_use_from_activity_runs_the_class_initializer() {
    for code in [
        vec![0x0063, 6, 0xe],
        vec![0x0022, 16, 0xe],
        vec![0x0071, 19, 0, 0xe],
    ] {
        let mut loaded = launch(&[0xe]);
        method(&mut loaded, 12).code.as_mut().unwrap().instructions = code;
        assert!(
            matches!(launch_apk(&loaded),Err(InterpreterError::NativeLibrary{library:Some(name),..}) if name=="required")
        );
    }
}

#[test]
fn intermediate_application_classes_inherit_context_semantics() {
    for invoke in [0x306e, 0x306f] {
        let loaded = launch(&[
            0x2020, 15, 0x0039, 3, 0xff, // Boot instanceof ContextWrapper
            0x2020, 5, 0x0039, 3, 0xff, // Boot instanceof Context
            0x001a, 18, 0x0112, invoke, 17, 0x102, 0x000c, 0x0039, 3, 0xff, 0xe,
        ]);
        launch_apk(&loaded).unwrap();
    }
}

#[test]
fn activity_initializer_cannot_treat_static_native_declarations_as_no_ops() {
    let mut loaded = launch(&[0xe]);
    let native = method(&mut loaded, 19);
    native.access_flags |= 0x100;
    native.code = None;
    method(&mut loaded, 18).code.as_mut().unwrap().instructions = vec![0x0071, 19, 0, 0xe];
    method(&mut loaded, 12).code.as_mut().unwrap().instructions = vec![0x0063, 6, 0xe];
    assert!(
        matches!(launch_apk(&loaded), Err(InterpreterError::UnsupportedMethod { class_name, method_name, .. })
        if class_name=="Ltest/Gate;" && method_name=="touch")
    );
}
