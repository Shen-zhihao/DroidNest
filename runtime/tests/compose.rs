use droidnest_runtime::{BasicView, ComposeBridge, ComposeNodeBuilder};

#[test]
fn builds_minimal_compose_column() {
    let mut builder = ComposeBridge::new().begin_content();
    builder.text("Title").button("Continue").spacer(0, 8);

    assert_eq!(
        builder.finish(),
        BasicView::Column {
            children: vec![
                BasicView::Text {
                    text: "Title".to_string(),
                },
                BasicView::button("Continue"),
                BasicView::Spacer {
                    width: 0,
                    height: 8
                },
            ],
            spacing: 12,
            padding: 20,
        }
    );
}

#[test]
fn builds_minimal_compose_row() {
    let mut builder = ComposeNodeBuilder::row();
    builder.text("Left").text("Right");

    assert_eq!(
        builder.finish(),
        BasicView::Row {
            children: vec![
                BasicView::Text {
                    text: "Left".to_string(),
                },
                BasicView::Text {
                    text: "Right".to_string(),
                },
            ],
            spacing: 12,
            padding: 20,
        }
    );
}

#[test]
fn keeps_compose_blocker_as_a_diagnostic_view() {
    assert_eq!(
        ComposeBridge::diagnostic_for("Ly0/f0;->setContent"),
        BasicView::Diagnostic {
            title: "Compose Runtime".to_string(),
            detail: "Compose Runtime 桥接停在 Ly0/f0;->setContent".to_string(),
            first_unsupported_operation: Some("Ly0/f0;->setContent".to_string()),
        }
    );
}

#[test]
fn extracts_only_verified_direct_compose_text_calls() {
    assert_eq!(
        ComposeBridge::direct_text_call(
            "Landroidx/compose/material3/TextKt;",
            true,
            "V",
            &["Ljava/lang/String;".to_string()],
            "Text",
            Some("Hello"),
            true,
        ),
        Some(BasicView::text("Hello"))
    );
    assert_eq!(
        ComposeBridge::direct_text_call(
            "Landroidx/compose/material3/TextKt;",
            true,
            "V",
            &["Ljava/lang/String;".to_string()],
            "Text",
            None,
            true,
        ),
        None
    );
    assert_eq!(
        ComposeBridge::direct_text_call(
            "Landroidx/compose/material3/TextKt;",
            true,
            "V",
            &["Ljava/lang/String;".to_string()],
            "Text",
            Some("Hello"),
            false,
        ),
        None
    );
}

#[test]
#[ignore = "requires the Gradle-built samples/compose APK in DROIDNEST_COMPOSE_APK"]
fn renders_compiler_generated_column_row_and_button() {
    let apk = std::env::var_os("DROIDNEST_COMPOSE_APK").expect("set DROIDNEST_COMPOSE_APK");
    let loaded = droidnest_runtime::load_apk_activity(std::path::Path::new(&apk)).unwrap();
    let (_, execution) = droidnest_runtime::launch_apk(&loaded).unwrap();
    assert_eq!(
        execution.root_view,
        BasicView::Column {
            children: vec![
                BasicView::text("Compose sample"),
                BasicView::Spacer {
                    width: 0,
                    height: 4
                },
                BasicView::Row {
                    children: vec![
                        BasicView::text("Ready"),
                        BasicView::Button {
                            text: "Continue".into(),
                            target_id: Some(1)
                        }
                    ],
                    spacing: 8,
                    padding: 0,
                }
            ],
            spacing: 12,
            padding: 0,
        }
        .with_layout(droidnest_runtime::LayoutParams {
            width: droidnest_runtime::LayoutDimension::WrapContent,
            height: droidnest_runtime::LayoutDimension::WrapContent,
            padding: 20,
        })
    );
}

mod support;

fn compose_program(callback: &[u16], label: &[u16]) -> droidnest_runtime::DexFile {
    compose_program_with_action(callback, label, &[])
}

fn compose_program_with_action(
    callback: &[u16],
    label: &[u16],
    action: &[u16],
) -> droidnest_runtime::DexFile {
    use support::program::{Method, with_metadata};
    let types = [
        "LTest;", // 0
        "Landroidx/compose/ui/platform/ComposeView;",
        "LContent;",
        "LColumn;",
        "LRow;",
        "LButtonLabel;",
        "LClick;", // 2..6
        "Landroidx/compose/runtime/Composer;",
        "I",
        "V",
        "Ljava/lang/String;",
        "Landroidx/compose/foundation/layout/ColumnKt;",
        "Landroidx/compose/foundation/layout/RowKt;",
        "Landroidx/compose/material3/TextKt;",
        "Landroidx/compose/material3/ButtonKt;",
        "Landroidx/compose/foundation/layout/ColumnScope;",
        "Landroidx/compose/foundation/layout/RowScope;",
        "Lkotlin/jvm/functions/Function2;",
        "Lkotlin/jvm/functions/Function3;",
        "Lkotlin/jvm/functions/Function0;",
        "Landroidx/compose/ui/Modifier;",
        "Landroidx/compose/foundation/layout/Arrangement$Vertical;",
        "Landroidx/compose/ui/Alignment$Horizontal;",
        "Landroidx/compose/foundation/layout/Arrangement$Horizontal;",
        "Landroidx/compose/ui/Alignment$Vertical;",
        "Z",
        "Landroidx/compose/ui/graphics/Shape;",
        "Landroidx/compose/material3/ButtonColors;",
        "Landroidx/compose/material3/ButtonElevation;",
        "Landroidx/compose/foundation/BorderStroke;",
        "Landroidx/compose/foundation/layout/PaddingValues;",
        "Landroidx/compose/foundation/interaction/MutableInteractionSource;",
        "Landroid/view/View;",
        "Ljava/lang/Object;",
        "Ljava/lang/Number;",
    ];
    let external = |owner, name, params| Method {
        owner,
        name,
        params,
        result: 9,
        flags: 9,
        registers: 0,
        body: &[],
    };
    let bytes = with_metadata(
        &types,
        &["Title", "Status", "Continue"],
        &[
            // 0..5 are external references.
            external(1, "setContent", &[17]),
            external(0, "setContentView", &[32]),
            external(11, "Column", &[20, 21, 22, 18, 7, 8, 8]),
            external(12, "Row", &[20, 23, 24, 18, 7, 8, 8]),
            external(13, "Text", &[10, 7, 8]),
            external(
                14,
                "Button",
                &[19, 20, 25, 26, 27, 28, 29, 30, 31, 18, 7, 8, 8],
            ),
            Method {
                owner: 0,
                name: "onCreate",
                params: &[],
                result: 9,
                flags: 1,
                registers: 3,
                body: &[0x0022, 1, 0x0122, 2, 0x206e, 0, 0x10, 0x206e, 1, 2, 0xe],
            },
            // A wrong overload and an onClick body must never execute.
            Method {
                owner: 2,
                name: "invoke",
                params: &[],
                result: 9,
                flags: 1,
                registers: 1,
                body: &[0xff],
            },
            Method {
                owner: 2,
                name: "invoke",
                params: &[7, 8],
                result: 9,
                flags: 1,
                registers: 10,
                body: callback,
            },
            Method {
                owner: 3,
                name: "invoke",
                params: &[15, 7, 8],
                result: 9,
                flags: 1,
                registers: 11,
                body: &[
                    0x001a, 35, 0x9107, 0x0212, 0x3071, 4, 0x210, 0x0012, 0x0112, 0x0212, 0x0322,
                    4, 0x9407, 0x0512, 0x7612, 0x0777, 3, 0, 0xe,
                ],
            },
            Method {
                owner: 4,
                name: "invoke",
                params: &[16, 7, 8],
                result: 9,
                flags: 1,
                registers: 16,
                body: &[
                    0x001a, 36, 0xe107, 0x0212, 0x3071, 4, 0x210, 0x0022, 6, 0x0112, 0x1212,
                    0x0312, 0x0412, 0x0512, 0x0612, 0x0712, 0x0812, 0x0922, 5, 0xea07, 0x0b12,
                    0x0c12, 0x0d77, 5, 0, 0xe,
                ],
            },
            Method {
                owner: 5,
                name: "invoke",
                params: &[16, 7, 8],
                result: 9,
                flags: 1,
                registers: 5,
                body: label,
            },
            Method {
                owner: 6,
                name: "invoke",
                params: &[],
                result: 9,
                flags: 1,
                registers: 1,
                body: &[0xff],
            },
            // Real Kotlin bridges unbox the changed mask and invoke the typed overload.
            Method {
                owner: 34,
                name: "intValue",
                params: &[],
                result: 8,
                flags: 1,
                registers: 0,
                body: &[],
            },
            Method {
                owner: 2,
                name: "invoke",
                params: &[33, 33],
                result: 33,
                flags: 0x1041,
                registers: 3,
                body: &[0x106e, 13, 2, 0x020a, 0x0374, 8, 0, 0x0012, 0x0011],
            },
            Method {
                owner: 3,
                name: "invoke",
                params: &[33, 33, 33],
                result: 33,
                flags: 0x1041,
                registers: 4,
                body: &[0x106e, 13, 3, 0x030a, 0x0474, 9, 0, 0x0012, 0x0011],
            },
            Method {
                owner: 4,
                name: "invoke",
                params: &[33, 33, 33],
                result: 33,
                flags: 0x1041,
                registers: 4,
                body: &[0x106e, 13, 3, 0x030a, 0x0474, 10, 0, 0x0012, 0x0011],
            },
            Method {
                owner: 5,
                name: "invoke",
                params: &[33, 33, 33],
                result: 33,
                flags: 0x1041,
                registers: 4,
                body: &[0x106e, 13, 3, 0x030a, 0x0474, 11, 0, 0x0012, 0x0011],
            },
            external(7, "startReplaceGroup", &[8]),
            external(7, "endReplaceGroup", &[]),
            Method {
                owner: 6,
                name: "invoke",
                params: &[],
                result: 33,
                flags: 0x1041,
                registers: 1,
                body: action,
            },
        ],
        &[(2, 17), (3, 18), (4, 18), (5, 18), (6, 19)],
        &[(0, 33, "unknown", None), (0, 1, "host", Some(9))],
    );
    droidnest_runtime::DexFile::parse(&bytes).unwrap()
}

fn direct_compose(callback: &[u16], label: &[u16]) -> BasicView {
    run(compose_program(callback, label))
}

fn run(dex: droidnest_runtime::DexFile) -> BasicView {
    droidnest_runtime::interpret_activity_on_create(&dex, "Test")
        .unwrap()
        .root_view
}

const COLUMN: &[u16] = &[
    0x0012, 0x0112, 0x0212, 0x0322, 3, 0x8407, 0x0512, 0x7612, 0x0777, 2, 0, 0xe,
];
const LABEL: &[u16] = &[0x001a, 37, 0x3071, 4, 0x430, 0xe];

#[test]
fn executes_content_callbacks_in_order_without_running_on_click() {
    assert_eq!(
        direct_compose(COLUMN, LABEL),
        BasicView::Column {
            children: vec![
                BasicView::text("Title"),
                BasicView::Row {
                    children: vec![BasicView::text("Status"), BasicView::button("Continue")],
                    spacing: 0,
                    padding: 0,
                }
            ],
            spacing: 0,
            padding: 0
        }
    );
}

#[test]
fn a_broken_label_discards_partial_controls_and_keeps_the_failing_method() {
    let view = direct_compose(COLUMN, &[0x001a, 37, 0x3071, 4, 0x430, 0xff]);
    assert!(
        matches!(view,BasicView::Diagnostic {first_unsupported_operation: Some(ref op),ref detail,..} if op=="LButtonLabel;->invoke" && detail.contains("0xff")),
        "{view:?}"
    );
}

#[test]
fn empty_or_ambiguous_button_content_is_not_a_label() {
    for label in [
        &[0xe][..],
        &[0x001a, 37, 0x3071, 4, 0x430, 0x3071, 4, 0x430, 0xe],
    ] {
        assert!(direct_compose(COLUMN, label).is_diagnostic());
    }
}

#[test]
#[ignore = "requires Airhand 1.0.3 in DROIDNEST_AIRHAND_APK"]
fn isolated_airhand_activity_requires_an_initialized_application() {
    let apk = std::env::var_os("DROIDNEST_AIRHAND_APK").expect("set DROIDNEST_AIRHAND_APK");
    let loaded = droidnest_runtime::load_apk_activity(std::path::Path::new(&apk)).unwrap();
    for name in [
        loaded.class_name.as_str(),
        "app.airhand.android.ui.tv.TvActivity",
    ] {
        let outcome = droidnest_runtime::interpret_activity_on_create_with_resources(
            &loaded.dex,
            name,
            loaded.resources.as_ref(),
        )
        .unwrap();
        println!("{name} {outcome:?}");
        let BasicView::Diagnostic {
            detail,
            first_unsupported_operation: Some(operation),
            ..
        } = outcome.root_view
        else {
            panic!("unexpected Airhand outcome")
        };
        assert!(!detail.contains("instruction limit"));
        assert_eq!(operation, "Lapp/airhand/android/AirhandApp;->m", "{detail}");
        assert!(
            detail.contains("LE1/g;->b") && detail.contains("0x62"),
            "{detail}"
        );
    }
}

#[test]
fn truncated_text_argument_lists_and_wrong_composer_values_are_rejected() {
    // v8 in the root callback is the Composer, v9 is the changed mask.
    let short = &[0x001a, 35, 0x2071, 4, 0x80, 0xe];
    let wrong = &[0x001a, 35, 0x3071, 4, 0x990, 0xe];
    for callback in [short, wrong] {
        assert!(direct_compose(callback, LABEL).is_diagnostic());
    }
}

const TITLE: &[u16] = &[0x001a, 35, 0x3071, 4, 0x980, 0xe];

#[test]
fn composition_waits_for_both_attachment_and_content() {
    let mut first = compose_program(TITLE, LABEL);
    first.classes[0].methods[0]
        .code
        .as_mut()
        .unwrap()
        .instructions = vec![0x0022, 1, 0x0122, 2, 0x206e, 1, 2, 0x206e, 0, 0x10, 0xe];
    assert_eq!(run(first), BasicView::text("Title"));
}

#[test]
fn a_disconnected_view_never_runs_its_failing_callback() {
    let mut dex = compose_program(TITLE, LABEL);
    let entry = dex.classes[0].methods[0].code.as_mut().unwrap();
    entry
        .instructions
        .splice(0..0, [0x0022, 1, 0x0122, 6, 0x206e, 0, 0x10]);
    assert_eq!(run(dex), BasicView::text("Title"));
}

#[test]
fn dispatch_requires_function_membership_and_executes_the_erased_bridge() {
    let mut dex = compose_program(TITLE, LABEL);
    dex.classes[1].interfaces.clear();
    assert!(run(dex).is_diagnostic());
    let mut dex = compose_program(TITLE, LABEL);
    let bridge = dex.classes[1]
        .methods
        .iter_mut()
        .find(|m| m.method_index == 14)
        .unwrap();
    bridge.code.as_mut().unwrap().instructions = vec![0xff];
    assert!(run(dex).is_diagnostic());
}

#[test]
fn an_unresolved_static_field_cannot_select_a_ui_branch() {
    let mut callback = vec![0x0062, 0, 0x0039, 3, 0xff];
    callback.extend(TITLE);
    assert!(direct_compose(&callback, LABEL).is_diagnostic());
}

#[test]
fn callbacks_cannot_replace_a_parent_group_with_their_own() {
    let mut parent = vec![0x2072, 18, 0x98];
    parent.extend_from_slice(&COLUMN[..COLUMN.len() - 1]);
    parent.extend([0x1072, 19, 8, 0xe]);
    let mut child = vec![0x1072, 19, 3, 0x2072, 18, 0x43];
    child.extend(LABEL);
    assert!(direct_compose(&parent, &child).is_diagnostic());
}

fn interactive_compose(action: &[u16]) -> droidnest_runtime::LoadedActivity {
    let dex = compose_program_with_action(COLUMN, LABEL, action);
    droidnest_runtime::LoadedActivity {
        dex_version: dex.version.clone(),
        declared_method_count: dex.method_count,
        package_name: "test".into(),
        application_class: "android.app.Application".into(),
        class_name: "Test".into(),
        on_create_code_units: None,
        dex,
        resources: None,
    }
}

#[test]
fn compose_defers_the_erased_click_method_and_stops_after_failure() {
    let loaded = interactive_compose(&[0xff]);
    let (mut session, _, launch) = droidnest_runtime::ActivitySession::start(&loaded).unwrap();
    let view = serde_json::to_value(launch.root_view).unwrap();
    let target = view["children"][1]["children"][1]["targetId"]
        .as_u64()
        .expect("click ID") as u32;
    assert!(matches!(
        session.click(target),
        Err(droidnest_runtime::InterpreterError::UnsupportedOpcode { opcode: 0xff, .. })
    ));
    assert_eq!(session.click(target).unwrap(), None);
}

#[test]
fn compose_button_respects_explicit_disabled_and_default_enabled_masks() {
    for (mask, enabled) in [(0x0c12, false), (0x4c12, true)] {
        let mut loaded = interactive_compose(&[0x0012, 0x0011]);
        let row = loaded
            .dex
            .classes
            .iter_mut()
            .find(|c| c.descriptor == "LRow;")
            .unwrap();
        let method = row
            .methods
            .iter_mut()
            .find(|m| m.method_index == 10)
            .unwrap();
        let code = &mut method.code.as_mut().unwrap().instructions;
        *code.iter_mut().find(|word| **word == 0x1212).unwrap() = 0x0212; // enabled = false
        *code.iter_mut().find(|word| **word == 0x0c12).unwrap() = mask;
        let (mut session, _, launch) = droidnest_runtime::ActivitySession::start(&loaded).unwrap();
        let view = serde_json::to_value(&launch.root_view).unwrap();
        let target = &view["children"][1]["children"][1]["targetId"];
        assert_eq!(target.is_u64(), enabled, "{view}");
        if enabled {
            assert_eq!(
                session.click(target.as_u64().unwrap() as u32).unwrap(),
                Some(launch.root_view)
            );
        } else {
            assert_eq!(session.click(1).unwrap(), None);
        }
    }
}

#[test]
fn compose_rejects_invalid_erased_return_and_undeclared_static_writes() {
    for body in [&[0x1012, 0x0011][..], &[0x0012, 0x0069, 0, 0x0011]] {
        let loaded = interactive_compose(body);
        let (mut session, _, _) = droidnest_runtime::ActivitySession::start(&loaded).unwrap();
        assert!(session.click(1).is_err());
    }
}

#[test]
fn content_cannot_replace_the_activity_root_mid_render() {
    let mut label = vec![0x206e, 1, 0x21];
    label.extend(LABEL);
    let result = direct_compose(COLUMN, &label);
    assert!(
        matches!(result,BasicView::Diagnostic{first_unsupported_operation:Some(ref op),..} if op=="LTest;->setContentView"),
        "{result:?}"
    );
}

#[test]
fn click_can_replace_compose_content_with_text_through_a_typed_bridge() {
    // Capture the attached ComposeView after its initial render. When clicked,
    // the replacement content sees that host and renders just its title.
    let mut loaded = interactive_compose(&[0x0062, 1, 0x0122, 2, 0x206e, 0, 0x10, 0x0012, 0x0011]);
    for method in loaded
        .dex
        .classes
        .iter_mut()
        .flat_map(|class| &mut class.methods)
    {
        let code = method.code.as_mut().unwrap();
        match method.method_index {
            6 => {
                code.instructions.pop();
                code.instructions.extend([0x0069, 1, 0xe]);
            }
            8 => {
                let mut content = vec![0x0062, 1, 0x0038, 2 + TITLE.len() as u16];
                content.extend(TITLE);
                content.extend(COLUMN);
                code.instructions = content;
            }
            14 => {
                code.instructions.splice(0..0, [0x011f, 7]);
            }
            20 => {
                code.registers_size = 3;
            }
            _ => {}
        }
    }
    let (mut session, _, launch) = droidnest_runtime::ActivitySession::start(&loaded).unwrap();
    let target =
        serde_json::to_value(launch.root_view).unwrap()["children"][1]["children"][1]["targetId"]
            .as_u64()
            .unwrap() as u32;
    assert_eq!(
        session.click(target).unwrap(),
        Some(BasicView::text("Title"))
    );
    assert_eq!(session.click(target).unwrap(), None);
}
