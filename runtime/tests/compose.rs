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
                BasicView::Button {
                    text: "Continue".to_string(),
                },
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
