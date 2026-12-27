use crate::view::{BasicView, LayoutParams};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ComposeLayout {
    Column,
    Row,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComposeBridge;

impl Default for ComposeBridge {
    fn default() -> Self {
        Self::new()
    }
}

impl ComposeBridge {
    pub fn new() -> Self {
        Self
    }

    pub fn begin_content(&self) -> ComposeNodeBuilder {
        ComposeNodeBuilder::column()
    }

    pub fn diagnostic() -> BasicView {
        Self::diagnostic_for("Compose Runtime")
    }

    pub fn diagnostic_for(blocking_method: impl Into<String>) -> BasicView {
        let blocking_method = blocking_method.into();
        BasicView::diagnostic_with_operation(
            "Compose Runtime",
            format!("Compose Runtime 桥接停在 {blocking_method}"),
            Some(blocking_method),
        )
    }

    pub fn direct_text_call(
        class_name: &str,
        is_static: bool,
        return_type: &str,
        parameter_types: &[String],
        method_name: &str,
        text: Option<&str>,
        compose_content_active: bool,
    ) -> Option<BasicView> {
        if !compose_content_active
            || !is_static
            || return_type != "V"
            || !matches!(method_name, "Text" | "Text--4IGK_g")
            || !matches!(
                class_name,
                "Landroidx/compose/material3/TextKt;" | "Landroidx/compose/material/TextKt;"
            )
            || parameter_types.first().map(String::as_str) != Some("Ljava/lang/String;")
        {
            return None;
        }
        text.map(BasicView::text)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComposeNodeBuilder {
    layout: ComposeLayout,
    children: Vec<BasicView>,
    spacing: u32,
    padding: u32,
}

impl ComposeNodeBuilder {
    pub fn column() -> Self {
        Self {
            layout: ComposeLayout::Column,
            children: Vec::new(),
            spacing: 12,
            padding: 20,
        }
    }

    pub fn row() -> Self {
        Self {
            layout: ComposeLayout::Row,
            children: Vec::new(),
            spacing: 12,
            padding: 20,
        }
    }

    pub fn text(&mut self, value: impl Into<String>) -> &mut Self {
        self.children.push(BasicView::text(value));
        self
    }

    pub fn button(&mut self, value: impl Into<String>) -> &mut Self {
        self.children.push(BasicView::button(value));
        self
    }

    pub fn spacer(&mut self, width: u32, height: u32) -> &mut Self {
        self.children.push(BasicView::Spacer { width, height });
        self
    }

    pub fn finish(self) -> BasicView {
        match self.layout {
            ComposeLayout::Column => BasicView::Column {
                children: self.children,
                spacing: self.spacing,
                padding: self.padding,
            },
            ComposeLayout::Row => BasicView::Row {
                children: self.children,
                spacing: self.spacing,
                padding: self.padding,
            },
        }
    }
}

// Scopes are driven by executed calls. A measure policy alone does not create a node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Container {
    Column,
    Row,
    Button(Option<u32>),
}

#[derive(Default)]
pub(crate) struct Composition {
    roots: Vec<BasicView>,
    frames: Vec<Frame>,
}

struct Frame {
    kind: Option<Container>,
    children: Vec<BasicView>,
    created: bool,
    inline: bool,
    spacing: u32,
    modifier: Option<LayoutParams>,
}

impl Composition {
    pub fn depth(&self) -> usize {
        self.frames.len()
    }

    pub fn start(&mut self, kind: Option<Container>) -> bool {
        // Bound both the recursive View model and the host's JSON depth.
        if self.frames.len() >= 32 {
            return false;
        }
        self.frames.push(Frame {
            kind,
            children: Vec::new(),
            created: kind.is_some(),
            inline: kind.is_none(),
            spacing: 0,
            modifier: None,
        });
        true
    }

    pub fn create(&mut self) -> bool {
        let Some(frame) = self.frames.last_mut() else {
            return false;
        };
        if frame.created {
            return false;
        }
        frame.created = true;
        true
    }

    pub fn set_policy(&mut self, kind: Container, spacing: u32) -> bool {
        let Some(frame) = self.frames.last_mut() else {
            return false;
        };
        if !frame.created || frame.kind.is_some() {
            return false;
        }
        frame.kind = Some(kind);
        frame.spacing = spacing;
        true
    }

    pub fn set_modifier(&mut self, params: LayoutParams) -> bool {
        let Some(frame) = self.frames.last_mut() else {
            return false;
        };
        if !frame.created || frame.modifier.is_some() {
            return false;
        }
        frame.modifier = Some(params);
        true
    }

    pub fn emit(&mut self, node: BasicView) -> bool {
        if let Some(parent) = self.frames.last_mut() {
            if parent.kind.is_none() {
                return false;
            }
            parent.children.push(node);
        } else {
            self.roots.push(node);
        }
        true
    }

    pub fn close(&mut self, expected: Option<Container>) -> bool {
        let Some(Frame {
            kind: Some(kind),
            children,
            spacing,
            modifier,
            inline,
            ..
        }) = self.frames.pop()
        else {
            return false;
        };
        if inline != expected.is_none()
            || expected.is_some_and(|v| v != kind)
            || children.is_empty()
        {
            return false;
        }
        let view = match kind {
            Container::Column => BasicView::Column {
                children,
                spacing,
                padding: 0,
            },
            Container::Row => BasicView::Row {
                children,
                spacing,
                padding: 0,
            },
            Container::Button(target_id) => {
                let mut children = children.into_iter();
                let (Some(BasicView::Text { text }), None) = (children.next(), children.next())
                else {
                    return false;
                };
                BasicView::Button { text, target_id }
            }
        };
        self.emit(match modifier {
            Some(params) => view.with_layout(params),
            None => view,
        })
    }

    pub fn finish(mut self) -> Option<BasicView> {
        if !self.frames.is_empty() || self.roots.len() != 1 {
            return None;
        }
        self.roots.pop()
    }
}
