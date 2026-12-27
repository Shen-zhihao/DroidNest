// Guest View references retain identity through moves, fields and callbacks.
// A serializable BasicView is materialized only at a protocol boundary.
use std::collections::{BTreeMap, BTreeSet};

use super::{Execution, InterpreterError, RegisterValue, execute_method, find_method, unsupported};
use crate::{
    BasicView, DexFile, DexMethodReference, LayoutDimension, LayoutParams, LoadedActivity,
    RuntimeResources,
};

const VIEW: &str = "Landroid/view/View;";
const LISTENER: &str = "Landroid/view/View$OnClickListener;";
const BUTTON: &str = "Landroid/widget/Button;";
const TEXT_VIEW: &str = "Landroid/widget/TextView;";
const LINEAR: &str = "Landroid/widget/LinearLayout;";
const MAX_DEPTH: usize = 48;

struct Widget {
    shape: BasicView,
    children: Vec<usize>,
    parent: Option<usize>,
    listener: Option<RegisterValue>,
    enabled: bool,
    clickable: bool,
    layout: Option<LayoutParams>,
    class_name: String,
}

impl Widget {
    fn accepts_click(&self) -> bool {
        self.enabled && self.clickable && self.listener.is_some()
    }
}

fn dimension(value: i32) -> Result<LayoutDimension, InterpreterError> {
    match value {
        -2 => Ok(LayoutDimension::WrapContent),
        -1 => Ok(LayoutDimension::MatchParent),
        0.. => Ok(LayoutDimension::Dp {
            value: value as u32,
        }),
        _ => Err(InterpreterError::InvalidViewArgument),
    }
}

#[derive(Default)]
pub(super) struct Widgets {
    nodes: BTreeMap<usize, Widget>,
    published: BTreeSet<usize>,
    pub root: Option<usize>,
}

impl Execution {
    fn new_view(&mut self, class_name: &str, shape: BasicView) -> RegisterValue {
        let object = self.allocate(class_name);
        if let RegisterValue::Instance { id, .. } = object {
            self.widgets.nodes.insert(
                id,
                Widget {
                    shape,
                    children: vec![],
                    parent: None,
                    listener: None,
                    enabled: true,
                    clickable: false,
                    layout: None,
                    class_name: class_name.into(),
                },
            );
        }
        object
    }

    pub(super) fn new_instance(&mut self, descriptor: &str) -> RegisterValue {
        let shape = match descriptor {
            LINEAR | "Landroid/widget/FrameLayout;" => BasicView::column(),
            TEXT_VIEW | "Landroidx/appcompat/widget/AppCompatTextView;" => BasicView::text(""),
            BUTTON | "Lcom/google/android/material/button/MaterialButton;" => BasicView::button(""),
            "Landroid/widget/ImageView;" => BasicView::Image {
                system_name: "photo".into(),
            },
            "Landroid/widget/ScrollView;" => BasicView::Scroll {
                child: Box::new(BasicView::column()),
                padding: 0,
            },
            "Landroid/content/Intent;" => return RegisterValue::Intent { target_class: None },
            _ => return self.allocate(descriptor),
        };
        self.new_view(descriptor, shape)
    }

    pub(super) fn factory_view(
        &mut self,
        name: &str,
        args: &[RegisterValue],
    ) -> Result<RegisterValue, InterpreterError> {
        use RegisterValue::{Instance, String as Text};
        Ok(match (name, args) {
            ("text", [Text(s)]) => self.new_view(TEXT_VIEW, BasicView::text(s.as_ref())),
            ("button", [Text(s)]) => self.new_view(BUTTON, BasicView::button(s.as_ref())),
            ("image", [Text(s)]) => self.new_view(
                "Landroid/widget/ImageView;",
                BasicView::Image {
                    system_name: s.to_string(),
                },
            ),
            ("column", []) => self.new_view(LINEAR, BasicView::column()),
            ("row", []) => self.new_view(LINEAR, BasicView::row()),
            ("scroll", [Instance { id, .. }]) => {
                let parent = self.new_instance("Landroid/widget/ScrollView;");
                if let Instance { id: parent_id, .. } = parent {
                    self.widgets.attach_child(parent_id, *id)?;
                }
                parent
            }
            _ => return Err(InterpreterError::InvalidViewArgument),
        })
    }
}

impl Widgets {
    pub fn contains(&self, id: usize) -> bool {
        self.nodes.contains_key(&id)
    }

    fn attach_child(&mut self, parent: usize, child: usize) -> Result<(), InterpreterError> {
        let invalid = InterpreterError::InvalidViewArgument;
        let Some(node) = self.nodes.get(&parent) else {
            return Err(invalid);
        };
        match &node.shape {
            BasicView::Column { .. } | BasicView::Row { .. } => {}
            BasicView::Scroll { .. } if node.children.is_empty() => {}
            _ => return Err(invalid),
        }
        if self.nodes.get(&child).is_none_or(|n| n.parent.is_some()) || self.root == Some(child) {
            return Err(invalid);
        }
        // Disallow sharing and cycles before constructing the recursive snapshot.
        let mut ancestor = Some(parent);
        let mut depth = 0;
        while let Some(id) = ancestor {
            if id == child {
                return Err(invalid);
            }
            depth += 1;
            if depth > MAX_DEPTH {
                return Err(InterpreterError::ExecutionLimit);
            }
            ancestor = self.nodes[&id].parent;
        }
        self.nodes.get_mut(&parent).unwrap().children.push(child);
        self.nodes.get_mut(&child).unwrap().parent = Some(parent);
        Ok(())
    }

    pub fn snapshot(&mut self) -> Result<BasicView, InterpreterError> {
        let id = self.root.ok_or(InterpreterError::ViewMissing)?;
        Self::snapshot_node(&self.nodes, &mut self.published, id, 0)
    }

    fn snapshot_node(
        nodes: &BTreeMap<usize, Widget>,
        published: &mut BTreeSet<usize>,
        id: usize,
        depth: usize,
    ) -> Result<BasicView, InterpreterError> {
        if depth > MAX_DEPTH {
            return Err(InterpreterError::ExecutionLimit);
        }
        let node = nodes
            .get(&id)
            .ok_or(InterpreterError::InvalidViewArgument)?;
        let mut view = node.shape.clone();
        if node.accepts_click()
            && let BasicView::Button { target_id, .. } = &mut view
        {
            published.insert(id);
            *target_id = Some(id as u32);
        }
        for &child in &node.children {
            if !view.append_child(Self::snapshot_node(nodes, published, child, depth + 1)?) {
                return Err(InterpreterError::InvalidViewArgument);
            }
        }
        Ok(match &node.layout {
            Some(params) => view.with_layout(params.clone()),
            None => view,
        })
    }

    fn attached(&self, id: usize) -> bool {
        let mut current = Some(id);
        while let Some(index) = current {
            if self.root == Some(index) {
                return true;
            }
            current = self.nodes.get(&index).and_then(|n| n.parent);
        }
        false
    }

    pub fn trace(&self, id: usize, pending: &mut Vec<usize>) {
        if let Some(node) = self.nodes.get(&id) {
            pending.extend(&node.children);
            pending.extend(node.parent);
            if let Some(RegisterValue::Instance { id, .. }) = &node.listener {
                pending.push(*id);
            }
        }
    }

    // Retire the published ID without keeping its old subtree alive.
    pub fn release(&mut self, id: usize) -> bool {
        self.nodes.remove(&id);
        !self.published.contains(&id)
    }

    pub fn has_actions(&self) -> bool {
        self.nodes
            .iter()
            .any(|(&id, n)| n.accepts_click() && self.attached(id))
    }

    pub fn invoke(
        &mut self,
        dex: &DexFile,
        resources: Option<&RuntimeResources>,
        reference: &DexMethodReference,
        args: &[RegisterValue],
        opcode: u8,
    ) -> Result<Option<RegisterValue>, InterpreterError> {
        use RegisterValue::{Instance, Int, String as Text};
        let [Instance { id, .. }, rest @ ..] = args else {
            return Err(InterpreterError::InvalidViewArgument);
        };
        let node = self
            .nodes
            .get_mut(id)
            .ok_or(InterpreterError::InvalidViewArgument)?;
        let params = reference.parameter_types.as_slice();
        let owner = reference.declaring_class.as_str();
        if !dex.is_subtype(&node.class_name, owner) {
            return Err(unsupported(reference, opcode));
        }
        let group = dex.is_subtype(owner, "Landroid/view/ViewGroup;");
        if group
            && reference.name == "getChildAt"
            && reference.return_type == VIEW
            && params == ["I"]
            && let [Int(index)] = rest
        {
            let Some(&child) = node.children.get(*index as usize) else {
                return Ok(Some(Int(0)));
            };
            return Ok(Some(Instance {
                id: child,
                class_name: self.nodes[&child].class_name.clone(),
            }));
        }
        if reference.return_type != "V" {
            return Err(unsupported(reference, opcode));
        }
        match (reference.name.as_str(), rest) {
            ("addView", [Instance { id: child, .. }]) if params == [VIEW] && group => {
                self.attach_child(*id, *child)?
            }
            ("addView", [Instance { id: child, .. }, Int(width), Int(height)])
                if params == [VIEW, "I", "I"] && group =>
            {
                let params = LayoutParams {
                    width: dimension(*width)?,
                    height: dimension(*height)?,
                    padding: 0,
                };
                self.attach_child(*id, *child)?;
                self.nodes.get_mut(child).unwrap().layout = Some(params);
            }
            ("removeView", [Instance { id: child, .. }]) if params == [VIEW] && group => {
                if let Some(index) = node.children.iter().position(|value| value == child) {
                    node.children.remove(index);
                    self.nodes.get_mut(child).unwrap().parent = None;
                }
            }
            ("setEnabled", [Int(value)]) if params == ["Z"] => node.enabled = *value != 0,
            ("setClickable", [Int(value)]) if params == ["Z"] => node.clickable = *value != 0,
            ("setText", [value]) if dex.is_subtype(owner, TEXT_VIEW) => {
                let text = match value {
                    Text(text) if params == ["Ljava/lang/CharSequence;"] => text.to_string(),
                    Int(resource_id) if params == ["I"] => resources
                        .and_then(|table| table.table.resolve_string(*resource_id as u32))
                        .map(str::to_owned)
                        .ok_or(InterpreterError::InvalidViewArgument)?,
                    Int(0) if params == ["Ljava/lang/CharSequence;"] => String::new(),
                    _ => return Err(InterpreterError::InvalidViewArgument),
                };
                match &mut node.shape {
                    BasicView::Text { text: label } | BasicView::Button { text: label, .. } => {
                        *label = text
                    }
                    _ => return Err(InterpreterError::InvalidViewArgument),
                }
            }
            ("setOrientation", [Int(value)]) if params == ["I"] && owner == LINEAR => {
                node.shape = match value {
                    0 => BasicView::row(),
                    1 => BasicView::column(),
                    _ => return Err(InterpreterError::InvalidViewArgument),
                };
            }
            ("setImageResource", [Int(resource_id)])
                if params == ["I"] && matches!(node.shape, BasicView::Image { .. }) =>
            {
                node.shape = BasicView::Image {
                    system_name: format!("resource#{resource_id}"),
                };
            }
            ("setOnClickListener", [listener]) if params == [LISTENER] => {
                let BasicView::Button { .. } = &node.shape else {
                    return Err(unsupported(reference, opcode));
                };
                node.listener = match listener {
                    Int(0) => None,
                    Instance { class_name, .. }
                        if dex.is_subtype(class_name, LISTENER)
                            && click_method(dex, class_name).is_some() =>
                    {
                        Some(listener.clone())
                    }
                    _ => return Err(unsupported(reference, opcode)),
                };
                node.clickable = node.listener.is_some();
            }
            _ => return Err(unsupported(reference, opcode)),
        }
        Ok(None)
    }
}

fn click_method<'a>(dex: &'a DexFile, class_name: &str) -> Option<&'a crate::DexMethod> {
    let signature = DexMethodReference {
        declaring_class: LISTENER.into(),
        name: "onClick".into(),
        parameter_types: vec![VIEW.into()],
        return_type: "V".into(),
    };
    find_method(dex, class_name, &signature, false).filter(|m| m.access_flags & 0x503 == 1)
}

pub(super) fn click(
    state: &mut Execution,
    loaded: &LoadedActivity,
    target: u32,
) -> Result<Option<BasicView>, InterpreterError> {
    let id = target as usize;
    let Some(node) = state.widgets.nodes.get(&id) else {
        return Ok(None);
    };
    let Some(listener @ RegisterValue::Instance { class_name, .. }) = node.listener.as_ref() else {
        return Ok(None);
    };
    if !node.accepts_click() || !state.widgets.attached(id) {
        return Ok(None);
    }
    let method =
        click_method(&loaded.dex, class_name).ok_or(InterpreterError::InvalidMethodReference)?;
    let button = RegisterValue::Instance {
        class_name: node.class_name.clone(),
        id,
    };
    state.dispatching = true;
    execute_method(
        &loaded.dex,
        method,
        0,
        &[listener.clone(), button],
        loaded.resources.as_ref(),
        state,
    )?;
    state.dispatching = false;
    state.widgets.snapshot().map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retired_button_ids_do_not_pin_their_detached_parents_and_siblings() {
        let mut state = Execution::default();
        let _ = state.new_instance(LINEAR);
        let _ = state.new_instance(BUTTON);
        state.widgets.root = Some(0);
        state.widgets.attach_child(0, 1).unwrap();
        let button = state.widgets.nodes.get_mut(&1).unwrap();
        button.listener = Some(RegisterValue::Instance {
            class_name: "Ltest/Listener;".into(),
            id: 0,
        });
        button.clickable = true;
        for id in 2..102 {
            let _ = state.new_instance(TEXT_VIEW);
            state.widgets.attach_child(0, id).unwrap();
        }
        state.widgets.snapshot().unwrap();
        state.widgets.root = None;
        state.finish_event(0);
        assert!(state.reusable.contains(&0));
        assert!(!state.reusable.contains(&1));
        assert!(!state.widgets.contains(1));
        assert!(state.reusable.contains(&101));
    }
}
