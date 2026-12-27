// Values created by the Activity or a remembered initializer use the guest heap.
// A state change re-evaluates the installed content, never Activity.onCreate.
use std::collections::BTreeMap;

use super::{COMPOSER, FUNCTION0, FUNCTION3, OBJECT, erased_target, render};
use crate::interpreter::{Execution, InterpreterError, RegisterValue, execute_method};
use crate::{BasicView, DexFile, DexMethodReference, LoadedActivity};
use RegisterValue::{
    BoxedBoolean, BoxedInt, Composer, Instance, Int, MutableState, String as Text,
};

const MUTABLE: &str = "Landroidx/compose/runtime/MutableState;";
const STATE: &str = "Landroidx/compose/runtime/State;";
const POLICY: &str = "Landroidx/compose/runtime/SnapshotMutationPolicy;";

#[derive(Default)]
pub(in crate::interpreter) struct Interactions {
    pub(super) slots: super::remember::Slots,
    changed: bool,
    root: Option<(RegisterValue, String)>,
    callbacks: BTreeMap<u32, RegisterValue>,
    next_target: u32,
}

impl Interactions {
    pub(in crate::interpreter) fn clear_content(&mut self) {
        self.slots = Default::default();
        self.begin_frame();
    }

    pub(super) fn begin_frame(&mut self) {
        self.root = None;
        self.callbacks.clear();
        self.changed = false;
    }

    pub(in crate::interpreter) fn roots(&self) -> impl Iterator<Item = &RegisterValue> {
        self.callbacks
            .values()
            .chain(self.root.iter().map(|(callback, _)| callback))
            .chain(self.slots.roots())
    }

    pub(in crate::interpreter) fn active(&self) -> bool {
        self.root.is_some() && !self.callbacks.is_empty()
    }

    pub(super) fn installed(&mut self, callback: &RegisterValue, interface: &str) {
        // A callback can install text-only content and then change its state.
        // Retain that content through this event even without another button.
        self.root = Some((callback.clone(), interface.into()));
    }

    pub(super) fn register(&mut self, dex: &DexFile, args: &[RegisterValue]) -> Option<u32> {
        // Material 3 Button has enabled at index 2. Its default is true when
        // the corresponding bit in the trailing default mask is set.
        let [
            callback @ Instance { class_name, .. },
            _,
            Int(enabled),
            ..,
            Composer,
            Int(_),
            Int(mask),
        ] = args
        else {
            return None;
        };
        if mask & 4 == 0 && *enabled != 1 {
            return None;
        }
        let method = erased_target(dex, class_name, FUNCTION0, 0)?;
        if method.access_flags & 0x503 != 1 {
            return None;
        }
        self.next_target = self.next_target.checked_add(1)?;
        self.callbacks.insert(self.next_target, callback.clone());
        Some(self.next_target)
    }
}

fn scalar(value: &RegisterValue) -> bool {
    matches!(value, BoxedBoolean(_) | BoxedInt(_) | Text(_) | Int(0))
}

pub(super) fn invoke(
    dex: &DexFile,
    state: &mut Execution,
    reference: &DexMethodReference,
    args: &[RegisterValue],
    is_static: bool,
) -> Option<Result<Option<RegisterValue>, InterpreterError>> {
    let params = reference.parameter_types.as_slice();
    let owner = reference.declaring_class.as_str();
    let name = reference.name.as_str();
    let result = reference.return_type.as_str();
    let bindings = &mut state.interactions;
    match (owner, name, result, is_static, args) {
        (
            "Landroidx/compose/runtime/SnapshotStateKt;",
            "mutableStateOf$default",
            MUTABLE,
            true,
            [value, Int(0), Int(2), Int(0)],
        ) if (!state.composing || bindings.slots.has_pending_read())
            && (!state.dispatching || state.composing)
            && !state.app.starting
            && params == [OBJECT, POLICY, "I", OBJECT]
            && scalar(value) =>
        {
            let Instance { id, .. } = state.allocate(MUTABLE) else {
                unreachable!()
            };
            state.objects[id].items.push(value.clone());
            Some(Ok(Some(MutableState(id))))
        }
        (STATE | MUTABLE, "getValue", OBJECT, false, [MutableState(slot)]) if params.is_empty() => {
            Some(
                state
                    .objects
                    .get(*slot)
                    .and_then(|obj| obj.items.first())
                    .cloned()
                    .map(Some)
                    .ok_or(InterpreterError::InvalidOperand),
            )
        }
        (MUTABLE, "setValue", "V", false, [MutableState(slot), value])
            if params == [OBJECT] && state.dispatching && scalar(value) =>
        {
            let Some(stored) = state
                .objects
                .get_mut(*slot)
                .and_then(|obj| obj.items.first_mut())
            else {
                return Some(Err(InterpreterError::InvalidOperand));
            };
            if stored != value {
                *stored = value.clone();
                bindings.changed = true;
            }
            Some(Ok(None))
        }
        (
            "Landroidx/compose/runtime/internal/ComposableLambdaKt;",
            "rememberComposableLambda",
            "Landroidx/compose/runtime/internal/ComposableLambda;",
            true,
            [
                Int(_),
                Int(_),
                callback @ Instance { class_name, .. },
                Composer,
                Int(_),
            ],
        ) if state.composing
            && params == ["I", "Z", OBJECT, COMPOSER, "I"]
            && erased_target(dex, class_name, FUNCTION3, 3).is_some() =>
        {
            Some(Ok(Some(callback.clone())))
        }
        _ => None,
    }
}

pub(in crate::interpreter) fn click(
    state: &mut Execution,
    loaded: &LoadedActivity,
    target: u32,
) -> Result<Option<BasicView>, InterpreterError> {
    let Some(callback @ Instance { class_name, .. }) = state.interactions.callbacks.get(&target)
    else {
        return Ok(None);
    };
    let method = erased_target(&loaded.dex, class_name, FUNCTION0, 0)
        .ok_or(InterpreterError::InvalidMethodReference)?;
    let args = [callback.clone()];
    state.dispatching = true;
    execute_method(
        &loaded.dex,
        method,
        0,
        &args,
        loaded.resources.as_ref(),
        state,
    )?;
    state.dispatching = false;
    if state.interactions.changed {
        let (content, interface) = state
            .interactions
            .root
            .take()
            .ok_or(InterpreterError::ViewMissing)?;
        render(
            &loaded.dex,
            loaded.resources.as_ref(),
            state,
            0,
            &content,
            &interface,
        )?;
    }
    state
        .root_view
        .clone()
        .map(Some)
        .ok_or(InterpreterError::ViewMissing)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_noninteractive_replacement_can_still_refresh_during_the_current_callback() {
        let mut binding = Interactions::default();
        let content = Instance {
            id: 7,
            class_name: "Ltest/Content;".into(),
        };
        binding.installed(&content, "Lkotlin/jvm/functions/Function2;");
        assert!(!binding.active());
        assert_eq!(binding.root.as_ref().map(|(root, _)| root), Some(&content));
    }
}
