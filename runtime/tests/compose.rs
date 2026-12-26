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
