mod support;

use droidnest_runtime::{
    ActivityLifecycle, ActivityState, BasicView, interpret_activity_on_create, load_apk_activity,
};
use support::{
    Attr, Element, TempDir, build_axml, build_minimal_view_dex, manifest_element, write_zip,
};

#[test]
fn resolves_launch_activity_and_runs_minimal_lifecycle() {
    let directory = TempDir::new();
    let manifest = build_axml(
        &[
            manifest_element("com.example.activity", None, None),
            Element::at_depth("application", Vec::new(), 1),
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
    let dex = build_minimal_view_dex(
        "Lcom/example/activity/MainActivity;",
        "Landroid/app/Activity;",
    );
    let apk = directory.join("activity.apk");
    write_zip(
        &apk,
        &[("AndroidManifest.xml", &manifest), ("classes.dex", &dex)],
        true,
    );

    let loaded = load_apk_activity(&apk).expect("load launch activity");
    assert_eq!(loaded.class_name, "com.example.activity.MainActivity");
    assert_eq!(loaded.dex_version, "035");
    assert_eq!(loaded.declared_method_count, 2);
    assert_eq!(loaded.on_create_code_units, Some(30));
    let execution = interpret_activity_on_create(&loaded.dex, &loaded.class_name)
        .expect("interpret Activity onCreate");
    assert_eq!(execution.executed_instructions, 15);
    assert_eq!(
        execution.root_view,
        BasicView::Column {
            children: vec![
                BasicView::text("Hello from DroidNest"),
                BasicView::button("Tap me"),
            ],
            spacing: 12,
            padding: 20,
        }
    );

    let mut lifecycle = ActivityLifecycle::new(loaded.class_name);
    assert_eq!(lifecycle.state(), ActivityState::Loaded);
    assert_eq!(
        lifecycle.start().expect("start activity"),
        vec![
            ActivityState::Created,
            ActivityState::Started,
            ActivityState::Resumed
        ]
    );
    assert_eq!(lifecycle.state(), ActivityState::Resumed);
    assert_eq!(
        lifecycle.stop().expect("stop activity"),
        vec![
            ActivityState::Paused,
            ActivityState::Stopped,
            ActivityState::Destroyed
        ]
    );
    assert_eq!(lifecycle.state(), ActivityState::Destroyed);
}

fn execute(
    instructions: &[u16],
) -> Result<droidnest_runtime::ActivityExecution, droidnest_runtime::InterpreterError> {
    let mut dex = droidnest_runtime::DexFile::parse(&support::build_minimal_dex(
        "LTest;",
        "Landroid/app/Activity;",
    ))
    .unwrap();
    let code = dex.classes[0]
        .methods
        .iter_mut()
        .find(|m| m.name == "onCreate")
        .unwrap()
        .code
        .as_mut()
        .unwrap();
    code.registers_size = 6;
    code.instructions = instructions.to_vec();
    interpret_activity_on_create(&dex, "Test")
}

#[test]
fn signed_stack_cursor_reaches_minus_one_without_relaxing_the_limit() {
    // A descending stack walk. v4 starts at 0, v2 is the -1 sentinel.
    let result = execute(&[0x0412, 0xf212, 0x4235, 5, 0x04d8, 0xff04, 0xfc28, 0x000e]).unwrap();
    assert_eq!(result.executed_instructions, 7);
    assert_eq!(
        execute(&[0x0028]),
        Err(droidnest_runtime::InterpreterError::ExecutionLimit)
    );
}

#[test]
fn arithmetic_preserves_sources_and_wraps_at_32_bits() {
    // v2 = 2, v3 = 5. sub-int/2addr v3, v2. mul-int/lit16 v4, v3, 3.
    // add-int v5, v4, v2 must give 11 and leave v2 alone.
    execute(&[
        0x2212, 0x5312, 0x23b1, 0x34d2, 3, 0x0590, 0x0204, 0x0013, 11, 0x0532, 3, 0x00ff, 0x000e,
    ])
    .unwrap();
    execute(&[
        0x0014, 0xffff, 0x7fff, 0x00d8, 0x0100, 0x003a, 3, 0x00ff, 0x000e,
    ])
    .unwrap();
}

#[test]
fn non_null_references_take_the_nonzero_branch() {
    execute(&[0x001a, 1, 0x0039, 3, 0x00ff, 0x000e]).unwrap();
    execute(&[0x0022, 0, 0x0039, 3, 0x00ff, 0x000e]).unwrap();
}

#[test]
fn a_nested_integer_result_controls_the_callers_branch() {
    use support::program::{Method, dex};
    let bytes = dex(
        &["LTest;", "I", "V"],
        &[],
        &[
            Method {
                owner: 0,
                name: "value",
                params: &[1],
                result: 1,
                flags: 9,
                registers: 1,
                body: &[0x000f],
            },
            Method {
                owner: 0,
                name: "onCreate",
                params: &[],
                result: 2,
                flags: 1,
                registers: 2,
                body: &[0x1012, 0x1071, 0, 0, 0x000a, 0x0039, 3, 0x00ff, 0x000e],
            },
        ],
    );
    let dex = droidnest_runtime::DexFile::parse(&bytes).unwrap();
    let result = interpret_activity_on_create(&dex, "Test").unwrap();
    assert_eq!(result.executed_instructions, 6);
}

#[test]
fn selects_the_dex_defining_the_launcher_and_uses_its_local_indices() {
    let directory = TempDir::new();
    let manifest = build_axml(
        &[
            manifest_element("dev.example", None, None),
            Element::at_depth("application", vec![], 1),
            Element::at_depth(
                "activity",
                vec![Attr::android_string("name", support::ATTR_NAME, ".Main")],
                2,
            ),
        ],
        true,
    );
    let primary = support::build_minimal_dex("Lother/Foo;", "Ljava/lang/Object;");
    let launcher = build_minimal_view_dex("Ldev/example/Main;", "Landroid/app/Activity;");
    let apk = directory.join("multi.apk");
    write_zip(
        &apk,
        &[
            ("AndroidManifest.xml", &manifest),
            ("classes.dex", &primary),
            ("classes2.dex", &primary),
            ("classes3.dex", &launcher),
        ],
        true,
    );
    let loaded = load_apk_activity(&apk).unwrap();
    let result = interpret_activity_on_create(&loaded.dex, &loaded.class_name).unwrap();
    assert!(matches!(result.root_view, BasicView::Column { .. }));
}

#[test]
fn passed_wide_values_preserve_the_following_argument_in_range_calls() {
    use support::program::{Method, dex};
    let bytes = dex(
        &["LTest;", "I", "V", "J"],
        &[],
        &[
            Method {
                owner: 0,
                name: "value",
                params: &[3, 1],
                result: 1,
                flags: 9,
                registers: 3,
                body: &[0x020f],
            },
            Method {
                owner: 0,
                name: "onCreate",
                params: &[],
                result: 2,
                flags: 1,
                registers: 5,
                body: &[
                    0x0016, 7, 0x3212, 0x0377, 0, 0, 0x000a, 0x0232, 3, 0x00ff, 0x000e,
                ],
            },
        ],
    );
    let dex = droidnest_runtime::DexFile::parse(&bytes).unwrap();
    interpret_activity_on_create(&dex, "Test").unwrap();
    assert_eq!(
        execute(&[0x0516, 0, 0xe]).unwrap_err().code(),
        "invalid_register"
    );
}

#[test]
fn failed_helpers_do_not_fall_through_to_another_invoke() {
    use support::program::{Method, dex};
    let bytes = dex(
        &["LTest;", "V"],
        &[],
        &[
            Method {
                owner: 0,
                name: "broken",
                params: &[],
                result: 1,
                flags: 9,
                registers: 1,
                body: &[0x00ff],
            },
            Method {
                owner: 0,
                name: "onCreate",
                params: &[],
                result: 1,
                flags: 1,
                registers: 1,
                body: &[0x0071, 0, 0, 0x0028],
            },
        ],
    );
    let dex = droidnest_runtime::DexFile::parse(&bytes).unwrap();
    let result = interpret_activity_on_create(&dex, "Test").unwrap();
    assert!(
        matches!(result.root_view, BasicView::Diagnostic {first_unsupported_operation:Some(ref name), ref detail,..} if name=="LTest;->broken" && detail.contains("0xff"))
    );
}

#[test]
fn cmp_long_uses_both_words_and_signed_ordering() {
    // -1 < 0, with an overlapping move-wide v1, v0
    execute(&[
        0x0016, 0xffff, 0x0104, 0x0316, 0, 0x0031, 0x0301, 0x003a, 3, 0x00ff, 0x000e,
    ])
    .unwrap();
    assert!(execute(&[0x0016, 0, 0x0112, 0x0031, 0x0000, 0x000e]).is_err());
}

#[test]
fn array_length_and_element_updates_survive_a_register_alias() {
    let mut dex =
        droidnest_runtime::DexFile::parse(&support::build_minimal_dex("LTest;", "[I")).unwrap();
    let code = dex.classes[0].methods[1].code.as_mut().unwrap();
    code.registers_size = 6;
    // new-array v1, v0, [I; alias v2; store and load element 1, check length 3.
    code.instructions = vec![
        0x3012, 0x0123, 1, 0x1207, 0x1312, 0x7412, 0x044b, 0x0302, 0x0544, 0x0301, 0x5432, 3,
        0x00ff, 0x1221, 0x0232, 3, 0xff, 0xe,
    ];
    interpret_activity_on_create(&dex, "Test").unwrap();
    dex.classes[0].methods[1]
        .code
        .as_mut()
        .unwrap()
        .instructions[4] = 0x3312;
    assert_eq!(
        interpret_activity_on_create(&dex, "Test")
            .unwrap_err()
            .code(),
        "invalid_operand"
    );
}

#[test]
fn float_double_and_long_operations_share_dex_register_bits() {
    // 1f + 1f -> double, negate, double-to-float and compare with -2f.
    execute(&[
        0x0015, 0x3f80, 0x00c6, 0x0189, 0x1180, 0x138c, 0x0415, 0xc000, 0x052d, 0x0403, 0x0538, 3,
        0xff, 0xe,
    ])
    .unwrap();
    // Shift a signed wide pair up 32 bits and back, preserving the sign bit.
    execute(&[
        0xf012, 0x0081, 0x0213, 32, 0x20c3, 0x03a4, 0x0200, 0x3384, 0xf212, 0x3232, 3, 0xff, 0xe,
    ])
    .unwrap();
}

fn call_helper(
    params: &[u16],
    body: &[u16],
    entry: &[u16],
) -> Result<droidnest_runtime::ActivityExecution, droidnest_runtime::InterpreterError> {
    use support::program::{Method, dex};
    let bytes = dex(
        &["LTest;", "I", "V", "J"],
        &[],
        &[
            Method {
                owner: 0,
                name: "helper",
                params,
                result: 1,
                flags: 9,
                registers: 2,
                body,
            },
            Method {
                owner: 0,
                name: "onCreate",
                params: &[],
                result: 2,
                flags: 1,
                registers: 5,
                body: entry,
            },
        ],
    );
    let file = droidnest_runtime::DexFile::parse(&bytes).unwrap();
    interpret_activity_on_create(&file, "Test")
}

#[test]
fn a_nested_loop_or_recursion_exposes_the_limit_code() {
    for helper in [&[0x0028][..], &[0x0071, 0, 0, 0x000a, 0x000f]] {
        assert_eq!(
            call_helper(&[], helper, &[0x0071, 0, 0, 0xe])
                .unwrap_err()
                .code(),
            "execution_limit"
        );
    }
}

#[test]
fn rejects_integer_result_as_object_and_disjoint_wide_arguments() {
    let result = call_helper(&[], &[0x1012, 0x000f], &[0x0071, 0, 0, 0x000c, 0xe]);
    assert_eq!(result.unwrap_err().code(), "invalid_operand");
    // v0,v1 and v2,v3 are independent pairs. {v0,v3} is not a valid long.
    let result = call_helper(
        &[3],
        &[0x0012, 0x000f],
        &[0x0016, 11, 0x0216, 99, 0x2071, 0, 0x0030, 0xe],
    );
    assert_eq!(result.unwrap_err().code(), "invalid_operand");
}

#[test]
fn filled_arrays_validate_registers_and_feed_move_result_object() {
    let mut dex =
        droidnest_runtime::DexFile::parse(&support::build_minimal_dex("LTest;", "[I")).unwrap();
    for opcode in [0x2024, 0x0225] {
        let regs = if opcode == 0x2024 { 0x0010 } else { 0 };
        let code = dex.classes[0].methods[1].code.as_mut().unwrap();
        code.registers_size = 5;
        code.instructions = vec![
            0x2012, 0x3112, opcode, 1, regs, 0x020c, 0x2321, 0x3032, 3, 0xff, 0x1412, 0x0344,
            0x0402, 0x3132, 3, 0xff, 0xe,
        ];
        interpret_activity_on_create(&dex, "Test").unwrap();
    }
    dex.classes[0].methods[1]
        .code
        .as_mut()
        .unwrap()
        .instructions[4] = 4;
    assert_eq!(
        interpret_activity_on_create(&dex, "Test")
            .unwrap_err()
            .code(),
        "invalid_register"
    );
}

#[test]
fn boxed_boolean_values_keep_their_runtime_type() {
    use support::program::{Method, dex};
    let bytes = dex(
        &["LTest;", "V", "Z", "Ljava/lang/Boolean;"],
        &[],
        &[
            Method {
                owner: 0,
                name: "onCreate",
                params: &[],
                result: 1,
                flags: 1,
                registers: 3,
                body: &[
                    0x1012, 0x1071, 1, 0, 0x000c, 0x0120, 3, 0x0139, 3, 0xff, 0x000e,
                ],
            },
            Method {
                owner: 3,
                name: "valueOf",
                params: &[2],
                result: 3,
                flags: 9,
                registers: 0,
                body: &[],
            },
        ],
    );
    let parsed = droidnest_runtime::DexFile::parse(&bytes).unwrap();
    interpret_activity_on_create(&parsed, "Test").unwrap();
}
