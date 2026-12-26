use std::fmt;

use crate::axml::{AttributeValue, XmlElement, parse_elements};
use crate::resources::ResourceTable;
use crate::view::{BasicView, LayoutDimension, LayoutParams};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LayoutError {
    InvalidXml(String),
    EmptyLayout,
    UnknownView(String),
    InvalidAttribute(String),
}

impl fmt::Display for LayoutError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidXml(detail) => write!(formatter, "layout XML is invalid: {detail}"),
            Self::EmptyLayout => write!(formatter, "layout XML has no root View"),
            Self::UnknownView(name) => write!(formatter, "layout View is not supported: {name}"),
            Self::InvalidAttribute(name) => {
                write!(formatter, "layout attribute is invalid: {name}")
            }
        }
    }
}

impl std::error::Error for LayoutError {}

pub fn inflate_layout(resources: &ResourceTable, xml: &[u8]) -> Result<BasicView, LayoutError> {
    let elements = parse_elements(xml).map_err(LayoutError::InvalidXml)?;
    let Some(root) = elements.first() else {
        return Err(LayoutError::EmptyLayout);
    };
    let (view, next_index) = inflate_element(&elements, 0, resources)?;
    if next_index < elements.len() && elements[next_index].depth == root.depth {
        return Err(LayoutError::InvalidXml(
            "layout has multiple root Views".to_string(),
        ));
    }
    Ok(view)
}

fn inflate_element(
    elements: &[XmlElement],
    index: usize,
    resources: &ResourceTable,
) -> Result<(BasicView, usize), LayoutError> {
    let element = elements.get(index).ok_or(LayoutError::EmptyLayout)?;
    let parent_depth = element.depth;
    let mut children = Vec::new();
    let mut next_index = index + 1;
    while let Some(child) = elements.get(next_index) {
        if child.depth <= parent_depth {
            break;
        }
        if child.depth != parent_depth + 1 {
            return Err(LayoutError::InvalidXml(
                "layout View depths are not contiguous".to_string(),
            ));
        }
        let (child_view, child_next_index) = inflate_element(elements, next_index, resources)?;
        children.push(child_view);
        next_index = child_next_index;
    }

    let view = match element.name.as_str() {
        "TextView" | "AppCompatTextView" => BasicView::Text {
            text: text_attribute(element, resources).unwrap_or_default(),
        },
        "Button" | "MaterialButton" => BasicView::Button {
            text: text_attribute(element, resources).unwrap_or_default(),
        },
        "ImageView" => BasicView::Image {
            system_name: "photo".to_string(),
        },
        "ScrollView" | "HorizontalScrollView" => BasicView::Scroll {
            child: Box::new(
                children
                    .into_iter()
                    .next()
                    .unwrap_or_else(BasicView::column),
            ),
            padding: padding_attribute(element),
        },
        "LinearLayout" => {
            let spacing = padding_attribute(element);
            if orientation_attribute(element) == 0 {
                BasicView::Row {
                    children,
                    spacing: 0,
                    padding: spacing,
                }
            } else {
                BasicView::Column {
                    children,
                    spacing: 0,
                    padding: spacing,
                }
            }
        }
        "FrameLayout" | "ViewGroup" => BasicView::Column {
            children,
            spacing: 0,
            padding: padding_attribute(element),
        },
        "View" => BasicView::Spacer {
            width: 0,
            height: 0,
        },
        name => return Err(LayoutError::UnknownView(name.to_string())),
    };
    if let Some(params) = layout_params(element) {
        return Ok((view.with_layout(params), next_index));
    }
    Ok((view, next_index))
}

fn layout_params(element: &XmlElement) -> Option<LayoutParams> {
    let width = dimension_attribute(element, "layout_width", 0x0101_00f4);
    let height = dimension_attribute(element, "layout_height", 0x0101_00f5);
    let padding = padding_attribute(element);
    if width.is_none() && height.is_none() && padding == 0 {
        return None;
    }
    if element.name == "LinearLayout" && width.is_none() && height.is_none() {
        return None;
    }
    Some(LayoutParams {
        width: width.unwrap_or(LayoutDimension::WrapContent),
        height: height.unwrap_or(LayoutDimension::WrapContent),
        padding: if matches!(
            element.name.as_str(),
            "LinearLayout" | "FrameLayout" | "ViewGroup" | "ScrollView" | "HorizontalScrollView"
        ) {
            0
        } else {
            padding
        },
    })
}

fn dimension_attribute(
    element: &XmlElement,
    name: &str,
    resource_id: u32,
) -> Option<LayoutDimension> {
    let attribute = element.attributes.iter().find(|attribute| {
        attribute.name.as_deref() == Some(name) || attribute.resource_id == Some(resource_id)
    })?;
    match &attribute.value {
        AttributeValue::String(value) => match value.as_str() {
            "match_parent" | "fill_parent" => Some(LayoutDimension::MatchParent),
            "wrap_content" => Some(LayoutDimension::WrapContent),
            value => value
                .strip_suffix("dp")
                .or_else(|| value.strip_suffix("px"))
                .and_then(|value| value.parse::<u32>().ok())
                .map(|value| LayoutDimension::Dp {
                    value: value.min(4096),
                }),
        },
        AttributeValue::Integer(value) => match *value {
            -1 => Some(LayoutDimension::MatchParent),
            -2 => Some(LayoutDimension::WrapContent),
            value if value >= 0 => Some(LayoutDimension::Dp {
                value: (value as u32).min(4096),
            }),
            _ => None,
        },
        AttributeValue::Dimension(value) => decode_dimension(*value),
        _ => None,
    }
}

fn decode_dimension(value: u32) -> Option<LayoutDimension> {
    let unit = value & 0x0f;
    if unit > 5 {
        return None;
    }
    let radix = ((value >> 4) & 0x03) as usize;
    let raw_mantissa = (value >> 8) & 0x00ff_ffff;
    let mantissa = if raw_mantissa & 0x0080_0000 != 0 {
        (raw_mantissa | 0xff00_0000) as i32
    } else {
        raw_mantissa as i32
    };
    let multipliers = [
        0.00390625_f64,
        0.000244140625,
        0.000015258789,
        0.000000059604645,
    ];
    let pixels = (f64::from(mantissa) * multipliers[radix]).round();
    if pixels < 0.0 {
        return None;
    }
    Some(LayoutDimension::Dp {
        value: (pixels as u32).min(4096),
    })
}

fn text_attribute(element: &XmlElement, resources: &ResourceTable) -> Option<String> {
    let attribute = element.attributes.iter().find(|attribute| {
        attribute.name.as_deref() == Some("text") || attribute.resource_id == Some(0x0101_0034)
    })?;
    match &attribute.value {
        AttributeValue::String(value) => Some(value.clone()),
        AttributeValue::Reference(resource_id) => {
            resources.resolve_string(*resource_id).map(str::to_string)
        }
        _ => None,
    }
}

fn padding_attribute(element: &XmlElement) -> u32 {
    element
        .attributes
        .iter()
        .find(|attribute| {
            attribute.name.as_deref() == Some("padding")
                || attribute.resource_id == Some(0x0101_000d)
        })
        .and_then(|attribute| match attribute.value {
            AttributeValue::Integer(value) if value >= 0 => Some((value as u32).min(4096)),
            AttributeValue::Dimension(value) => match decode_dimension(value) {
                Some(LayoutDimension::Dp { value }) => Some(value),
                _ => None,
            },
            _ => None,
        })
        .unwrap_or(0)
}

fn orientation_attribute(element: &XmlElement) -> i64 {
    element
        .attributes
        .iter()
        .find(|attribute| {
            attribute.name.as_deref() == Some("orientation")
                || attribute.resource_id == Some(0x0101_0000)
        })
        .and_then(|attribute| match attribute.value {
            AttributeValue::Integer(value) => Some(value),
            _ => None,
        })
        .unwrap_or(1)
}
