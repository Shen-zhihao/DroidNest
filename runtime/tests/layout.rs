mod support;

use droidnest_runtime::{BasicView, ResourceTable, inflate_layout};
use support::{Attr, Element, build_axml};

#[test]
fn inflates_linear_layout_and_common_views() {
    let xml = build_axml(
        &[
            Element::at_depth(
                "LinearLayout",
                vec![
                    Attr::android_int("orientation", 0x0101_0000, 1),
                    Attr::android_int("padding", 0x0101_000d, 12),
                ],
                0,
            ),
            Element::at_depth(
                "TextView",
                vec![Attr::android_string("text", 0x0101_0034, "Hello layout")],
                1,
            ),
            Element::at_depth(
                "Button",
                vec![Attr::android_string("text", 0x0101_0034, "Continue")],
                1,
            ),
        ],
        true,
    );

    let view = inflate_layout(&ResourceTable::empty(), &xml).expect("inflate layout");

    assert_eq!(
        view,
        BasicView::Column {
            children: vec![
                BasicView::Text {
                    text: "Hello layout".to_string(),
                },
                BasicView::Button {
                    text: "Continue".to_string(),
                },
            ],
            spacing: 12,
            padding: 12,
        }
    );
}

#[test]
fn rejects_unknown_layout_root() {
    let xml = build_axml(&[Element::new("UnknownView", Vec::new())], true);

    assert!(inflate_layout(&ResourceTable::empty(), &xml).is_err());
}
