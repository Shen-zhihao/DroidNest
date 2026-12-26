mod support;

use droidnest_runtime::{BasicView, LayoutDimension, LayoutParams, ResourceTable, inflate_layout};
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
            spacing: 0,
            padding: 12,
        }
    );
}

#[test]
fn rejects_unknown_layout_root() {
    let xml = build_axml(&[Element::new("UnknownView", Vec::new())], true);

    assert!(inflate_layout(&ResourceTable::empty(), &xml).is_err());
}

#[test]
fn preserves_basic_layout_width_height_and_padding() {
    let xml = build_axml(
        &[
            Element::at_depth(
                "FrameLayout",
                vec![
                    Attr::android_int("layout_width", 0x0101_00f4, -1),
                    Attr::android_int("layout_height", 0x0101_00f5, -2),
                    Attr::android_int("padding", 0x0101_000d, 4),
                ],
                0,
            ),
            Element::at_depth(
                "TextView",
                vec![
                    Attr::android_dimension("layout_width", 0x0101_00f4, 0x0010_0001),
                    Attr::android_int("layout_height", 0x0101_00f5, -2),
                    Attr::android_int("padding", 0x0101_000d, 3),
                ],
                1,
            ),
        ],
        true,
    );

    let view = inflate_layout(&ResourceTable::empty(), &xml).expect("inflate layout params");

    assert_eq!(
        view,
        BasicView::Layout {
            child: Box::new(BasicView::Column {
                children: vec![BasicView::Layout {
                    child: Box::new(BasicView::Text {
                        text: String::new(),
                    }),
                    params: LayoutParams {
                        width: LayoutDimension::Dp { value: 16 },
                        height: LayoutDimension::WrapContent,
                        padding: 3,
                    },
                }],
                spacing: 0,
                padding: 4,
            }),
            params: LayoutParams {
                width: LayoutDimension::MatchParent,
                height: LayoutDimension::WrapContent,
                padding: 0,
            },
        }
    );
}
