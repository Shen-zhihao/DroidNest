use crate::view::BasicView;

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
            || method_name != "Text"
            || !class_name.ends_with("/TextKt;")
            || !(class_name.contains("/compose/material")
                || class_name.contains("/compose/foundation/text"))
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
        self.children.push(BasicView::Button { text: value.into() });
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
