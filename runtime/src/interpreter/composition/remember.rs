// Track only the Composer slots exercised by the DEX interpreter. A pass
// rebuilds the visible paths, so an omitted branch loses its remembered data.
use std::collections::BTreeMap;

use super::super::{InterpreterError, RegisterValue, Site};
use RegisterValue::EmptySlot;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub(super) enum Scope {
    Content(u32),
    Node,
    Restart(i32),
    Replace(i32),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
enum Operation {
    Enter(Scope),
    Changed,
    Remember,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
struct Position {
    method: u32,
    pc: usize,
    operation: Operation,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
struct Step {
    position: Position,
    occurrence: u32,
}

struct Frame {
    step: Step,
    occurrences: BTreeMap<Position, u32>,
    pending: Option<Step>,
}

type Path = Vec<Step>;

#[derive(Default)]
pub(in crate::interpreter) struct Slots {
    frames: Vec<Frame>,
    previous: BTreeMap<Path, RegisterValue>,
    current: BTreeMap<Path, RegisterValue>,
}

impl Slots {
    pub(super) fn roots(&self) -> impl Iterator<Item = &RegisterValue> {
        self.previous.values()
    }

    pub(super) fn finish(&mut self) -> Result<(), InterpreterError> {
        if !self.frames.is_empty() {
            return Err(InterpreterError::InvalidViewArgument);
        }
        self.previous = std::mem::take(&mut self.current);
        Ok(())
    }

    fn step(&mut self, site: Site, operation: Operation) -> Step {
        let position = Position {
            method: site.index,
            pc: site.pc,
            operation,
        };
        let occurrence = if let Some(parent) = self.frames.last_mut() {
            let count = parent.occurrences.entry(position).or_default();
            *count += 1;
            *count
        } else {
            0
        };
        Step {
            position,
            occurrence,
        }
    }

    pub(super) fn enter(&mut self, site: Site, scope: Scope) -> Result<(), InterpreterError> {
        if self.frames.len() >= 64 {
            return Err(InterpreterError::ExecutionLimit);
        }
        // The initial attachment and later clicks enter the root from different sites.
        let entry = if self.frames.is_empty() {
            Site::default()
        } else {
            site
        };
        let step = self.step(entry, Operation::Enter(scope));
        self.frames.push(Frame {
            step,
            occurrences: BTreeMap::new(),
            pending: None,
        });
        Ok(())
    }

    pub(super) fn leave(&mut self) -> Result<Scope, InterpreterError> {
        match self.frames.pop().map(|f| f.step.position.operation) {
            Some(Operation::Enter(scope)) => Ok(scope),
            _ => Err(InterpreterError::InvalidViewArgument),
        }
    }

    fn path(&self, slot: Step) -> Path {
        self.frames.iter().map(|f| f.step).chain([slot]).collect()
    }

    fn next(&mut self, site: Site, op: Operation) -> Result<Path, InterpreterError> {
        if self.current.len() >= 4096 {
            return Err(InterpreterError::ExecutionLimit);
        }
        let step = self.step(site, op);
        self.frames
            .last_mut()
            .ok_or(InterpreterError::InvalidViewArgument)?
            .pending = (op == Operation::Remember).then_some(step);
        Ok(self.path(step))
    }

    pub(super) fn changed(
        &mut self,
        site: Site,
        ty: &str,
        key: &RegisterValue,
    ) -> Result<bool, InterpreterError> {
        use RegisterValue::{Int, Wide};
        if matches!(key, RegisterValue::Object | RegisterValue::EmptySlot) {
            return Err(InterpreterError::InvalidOperand);
        }
        let path = self.next(site, Operation::Changed)?;
        let changed = match (ty, self.previous.get(&path), key) {
            ("F", Some(Int(old)), Int(new)) => {
                f32::from_bits(*old as u32) != f32::from_bits(*new as u32)
            }
            ("D", Some(Wide(old)), Wide(new)) => {
                f64::from_bits(*old as u64) != f64::from_bits(*new as u64)
            }
            (_, old, _) => old != Some(key),
        };
        self.current.insert(path, key.clone());
        Ok(changed)
    }

    pub(super) fn read(&mut self, site: Site) -> Result<RegisterValue, InterpreterError> {
        let path = self.next(site, Operation::Remember)?;
        let value = self.previous.remove(&path).unwrap_or(EmptySlot);
        self.current.insert(path, value.clone());
        Ok(value)
    }

    pub(super) fn has_pending_read(&self) -> bool {
        self.frames
            .last()
            .is_some_and(|frame| frame.pending.is_some())
    }

    pub(super) fn update(&mut self, value: &RegisterValue) -> Result<(), InterpreterError> {
        let pending = self.frames.last_mut().and_then(|f| f.pending.take());
        let Some(slot) = pending else {
            // While inserting a node, the inline Updater writes its boxed
            // composite key without first reading a remember slot.
            if matches!(value, RegisterValue::BoxedInt(_))
                && self.frames.last().is_some_and(|frame| {
                    frame.step.position.operation == Operation::Enter(Scope::Node)
                })
            {
                return Ok(());
            }
            return Err(InterpreterError::InvalidViewArgument);
        };
        let path = self.path(slot);
        *self
            .current
            .get_mut(&path)
            .ok_or(InterpreterError::InvalidViewArgument)? = value.clone();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use RegisterValue::Int;

    #[test]
    fn same_site_siblings_and_parent_slots_do_not_alias() {
        let mut slots = Slots::default();
        let site = Site::default();
        for pass in 0..2 {
            slots
                .enter(Site { pc: pass, ..site }, Scope::Content(0))
                .unwrap();
            let parent = slots.read(site).unwrap();
            for n in [1, 2] {
                slots.enter(site, Scope::Replace(7)).unwrap();
                assert_eq!(
                    slots.read(site).unwrap(),
                    if pass == 0 { EmptySlot } else { Int(n) }
                );
                slots.update(&Int(n)).unwrap();
                slots.leave().unwrap();
            }
            assert_eq!(parent, if pass == 0 { EmptySlot } else { Int(3) });
            slots.update(&Int(3)).unwrap();
            slots.leave().unwrap();
            slots.finish().unwrap();
        }
    }

    #[test]
    fn changed_keys_and_unvisited_slots_are_scoped_to_their_group() {
        let mut slots = Slots::default();
        let site = Site::default();
        for (key, changed, show, expected) in [
            (0, true, true, EmptySlot),
            (0, false, true, Int(7)),
            (1, true, false, EmptySlot),
            (1, false, true, EmptySlot),
        ] {
            slots.enter(site, Scope::Content(1)).unwrap();
            assert_eq!(slots.changed(site, "I", &Int(key)).unwrap(), changed);
            if show {
                slots.enter(site, Scope::Replace(2)).unwrap();
                assert_eq!(slots.read(site).unwrap(), expected);
                slots.update(&Int(7)).unwrap();
                slots.leave().unwrap();
            }
            slots.leave().unwrap();
            slots.finish().unwrap();
        }
    }

    fn invoke(
        state: &mut crate::interpreter::Execution,
        name: &str,
        params: &[&str],
        result: &str,
        args: &[RegisterValue],
    ) -> Result<Option<RegisterValue>, InterpreterError> {
        // Empty metadata is sufficient for the named Composer interface.
        let mut header = [0u8; 112];
        header[..8].copy_from_slice(b"dex\n035\0");
        header[32] = 112;
        header[36] = 112;
        header[40..44].copy_from_slice(&0x12345678u32.to_le_bytes());
        let dex = crate::DexFile::parse(&header).unwrap();
        let reference = crate::DexMethodReference {
            declaring_class: super::super::COMPOSER.into(),
            name: name.into(),
            parameter_types: params.iter().map(|p| p.to_string()).collect(),
            return_type: result.into(),
        };
        super::super::invoke(&dex, None, state, 0, &reference, args, 0x72)
    }

    #[test]
    fn an_inline_node_cannot_overwrite_a_cached_parent_value() {
        use RegisterValue::{BoxedInt, Composer, MutableState};
        let mut state = crate::interpreter::Execution {
            composing: true,
            ..Default::default()
        };
        for n in 0..3 {
            state
                .interactions
                .slots
                .enter(Site::default(), Scope::Content(0))
                .unwrap();
            let current = state.interactions.slots.read(Site::default()).unwrap();
            if n == 0 {
                state.interactions.slots.update(&MutableState(0)).unwrap();
            } else {
                assert_eq!(current, MutableState(0));
            }
            invoke(&mut state, "startReusableNode", &[], "V", &[Composer]).unwrap();
            assert!(state.tree.create());
            assert!(state.tree.set_policy(crate::compose::Container::Column, 0));
            assert!(state.tree.emit(crate::BasicView::text("content")));
            invoke(
                &mut state,
                "updateRememberedValue",
                &["Ljava/lang/Object;"],
                "V",
                &[Composer, BoxedInt(2)],
            )
            .unwrap();
            invoke(&mut state, "endNode", &[], "V", &[Composer]).unwrap();
            state.interactions.slots.leave().unwrap();
            state.interactions.slots.finish().unwrap();
            state.tree = Default::default();
        }
    }

    #[test]
    fn changed_reads_both_words_of_long_and_double_keys() {
        use RegisterValue::{Composer, Wide, WideHigh};
        for ty in ["J", "D"] {
            let mut state = crate::interpreter::Execution {
                composing: true,
                ..Default::default()
            };
            for (bits, result) in [(1, 1), (1, 0), (1 + (1i64 << 32), 1)] {
                state
                    .interactions
                    .slots
                    .enter(Site::default(), Scope::Content(0))
                    .unwrap();
                assert_eq!(
                    invoke(
                        &mut state,
                        "changed",
                        &[ty],
                        "Z",
                        &[Composer, Wide(bits), WideHigh]
                    )
                    .unwrap(),
                    Some(Int(result))
                );
                state.interactions.slots.leave().unwrap();
                state.interactions.slots.finish().unwrap();
            }
        }
    }

    #[test]
    fn unresolved_key_never_selects_a_cached_branch() {
        let mut state = crate::interpreter::Execution {
            composing: true,
            ..Default::default()
        };
        state
            .interactions
            .slots
            .enter(Site::default(), Scope::Content(0))
            .unwrap();
        assert_eq!(
            invoke(
                &mut state,
                "changed",
                &["Ljava/lang/Object;"],
                "Z",
                &[RegisterValue::Composer, RegisterValue::Object]
            ),
            Err(InterpreterError::InvalidOperand)
        );
    }
}
