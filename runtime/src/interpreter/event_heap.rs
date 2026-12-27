// Collect only between callbacks, when there are no live DEX register frames.
// All objects present at launch stay pinned, including Android framework owners.
use super::{Execution, InstanceData, RegisterValue};

impl Execution {
    pub(super) fn finish_event(&mut self, pinned: usize) {
        // Avoid scanning the heap for every click. A batch may consume part of
        // the free list without growing the arena at all.
        // Array elements have their own quota and can fill it with one object.
        if self.array_slots == self.pinned_array_slots
            && (self.objects.len() < pinned + 64 || !self.reusable.is_empty())
        {
            return;
        }
        self.reusable.clear();
        let mut live = vec![false; self.objects.len()];
        let mut pending: Vec<_> = (0..pinned).collect();
        pending.extend(self.widgets.root);
        pending.extend(
            self.statics
                .values()
                .chain(self.interactions.roots())
                .filter_map(instance_id),
        );
        while let Some(id) = pending.pop() {
            if std::mem::replace(&mut live[id], true) {
                continue;
            }
            self.widgets.trace(id, &mut pending);
            let object = &self.objects[id];
            pending.extend(
                object
                    .fields
                    .values()
                    .chain(&object.items)
                    .chain(object.callback.iter().map(|(value, _)| value))
                    .filter_map(instance_id),
            );
        }
        for (id, object) in self.objects.iter_mut().enumerate().skip(pinned) {
            if !live[id] {
                self.array_slots -= object.array_slots;
                *object = InstanceData::default();
                if self.widgets.release(id) {
                    self.reusable.push(id);
                }
            }
        }
    }
}

fn instance_id(value: &RegisterValue) -> Option<usize> {
    if let RegisterValue::Instance { id, .. } | RegisterValue::MutableState(id) = value {
        Some(*id)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn allocate(state: &mut Execution) -> (usize, RegisterValue) {
        let obj = state.allocate("Ltest/Holder;");
        (instance_id(&obj).unwrap(), obj)
    }

    #[test]
    fn reuses_dead_cycles_but_preserves_captured_objects_and_statics() {
        let mut state = Execution::default();
        let (root, _) = allocate(&mut state);
        let (capture, reference) = allocate(&mut state);
        let (child, item) = allocate(&mut state);
        let (shared, global) = allocate(&mut state);
        state.objects[root].fields.insert(1, reference);
        state.objects[capture].items.push(item);
        state.statics.insert(0, global);
        let (dead, cycle) = allocate(&mut state);
        state.objects[dead].items.push(cycle);
        for _ in 0..64 {
            allocate(&mut state);
        }
        state.finish_event(1);
        assert!(state.reusable.contains(&dead));
        for id in [root, capture, child, shared] {
            assert!(!state.reusable.contains(&id));
        }
        let size = state.objects.len();
        for _ in 0..65 {
            allocate(&mut state);
        }
        assert_eq!(state.objects.len(), size);
        assert!(state.objects[dead].items.is_empty());
    }

    #[test]
    fn large_temporary_arrays_are_reclaimed_even_under_the_batch_threshold() {
        let mut state = Execution::default();
        for _ in 0..4 {
            let (id, _) = allocate(&mut state);
            state.objects[id].array_slots = 32768;
            state.array_slots += 32768;
            state.finish_event(0);
            assert_eq!(state.array_slots, 0);
            assert_eq!(state.reusable.len(), 1);
        }
    }

    #[test]
    fn unattached_temporary_widgets_do_not_pin_the_entire_arena() {
        let mut state = Execution::default();
        for _ in 0..4 {
            for _ in 0..1000 {
                state.new_instance("Landroid/widget/TextView;");
            }
            state.finish_event(0);
            assert_eq!(state.objects.len(), 1000);
            assert!(!state.widgets.contains(999));
        }
    }

    #[test]
    fn releases_array_after_the_last_guest_reference_is_removed() {
        let mut state = Execution::default();
        let (root, _) = allocate(&mut state);
        let (array, value) = allocate(&mut state);
        state.array_slots = 40000;
        state.objects[array].array_slots = 40000;
        state.objects[root].fields.insert(1, value);
        state.finish_event(1);
        assert_eq!(state.array_slots, 40000);
        state.objects[root].fields.clear();
        state.finish_event(1);
        assert_eq!(state.array_slots, 0);
    }
}
