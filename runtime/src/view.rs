use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum LayoutDimension {
    WrapContent,
    MatchParent,
    Dp { value: u32 },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutParams {
    pub width: LayoutDimension,
    pub height: LayoutDimension,
    pub padding: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum BasicView {
    Frame {
        sequence: u32,
        width: u32,
        height: u32,
        png: String,
    },
    Empty,
    Text {
        text: String,
    },
    Diagnostic {
        title: String,
        detail: String,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            rename = "firstUnsupportedOperation"
        )]
        first_unsupported_operation: Option<String>,
    },
    Button {
        text: String,
        #[serde(rename = "targetId", default, skip_serializing_if = "Option::is_none")]
        target_id: Option<u32>,
    },
    Image {
        #[serde(rename = "systemName", alias = "system_name")]
        system_name: String,
    },
    Column {
        children: Vec<BasicView>,
        spacing: u32,
        padding: u32,
    },
    Row {
        children: Vec<BasicView>,
        spacing: u32,
        padding: u32,
    },
    Scroll {
        child: Box<BasicView>,
        padding: u32,
    },
    Spacer {
        width: u32,
        height: u32,
    },
    Layout {
        child: Box<BasicView>,
        params: LayoutParams,
    },
}

impl BasicView {
    pub fn is_diagnostic(&self) -> bool {
        matches!(self, Self::Diagnostic { .. })
    }

    pub fn is_empty(&self) -> bool {
        matches!(self, Self::Empty)
    }

    pub fn text(value: impl Into<String>) -> Self {
        Self::Text { text: value.into() }
    }

    pub fn button(text: impl Into<String>) -> Self {
        Self::Button {
            text: text.into(),
            target_id: None,
        }
    }

    pub fn diagnostic(title: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::diagnostic_with_operation(title, detail, None)
    }

    pub fn diagnostic_with_operation(
        title: impl Into<String>,
        detail: impl Into<String>,
        first_unsupported_operation: Option<String>,
    ) -> Self {
        Self::Diagnostic {
            title: title.into(),
            detail: detail.into(),
            first_unsupported_operation,
        }
    }

    pub fn column() -> Self {
        Self::Column {
            children: Vec::new(),
            spacing: 12,
            padding: 20,
        }
    }

    pub fn row() -> Self {
        Self::Row {
            children: Vec::new(),
            spacing: 12,
            padding: 20,
        }
    }

    pub fn with_layout(self, params: LayoutParams) -> Self {
        Self::Layout {
            child: Box::new(self),
            params,
        }
    }

    pub fn append_child(&mut self, child: BasicView) -> bool {
        match self {
            Self::Column { children, .. } | Self::Row { children, .. } => {
                children.push(child);
                true
            }
            Self::Scroll { child: current, .. } => {
                **current = child;
                true
            }
            Self::Layout { child: current, .. } => current.append_child(child),
            _ => false,
        }
    }
}
