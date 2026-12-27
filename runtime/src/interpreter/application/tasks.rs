// Cooperative startup tasks. No host thread is created and all guest methods
// still use the launch's interpreter, instruction counter and heap.
use super::super::find_method;
use super::{
    BridgeResult, Execution, InterpreterError, RegisterValue, execute_method, unsupported,
};
use crate::{DexFile, DexMethodReference, RuntimeResources};
use std::collections::{BTreeMap, VecDeque};

const FACTORY: &str = "Ljava/util/concurrent/ThreadFactory;";
const EXECUTOR: &str = "Ljava/util/concurrent/Executor;";
const SERVICE: &str = "Ljava/util/concurrent/ExecutorService;";
const RUNNABLE: &str = "Ljava/lang/Runnable;";
const THREAD: &str = "Ljava/lang/Thread;";
const STRING: &str = "Ljava/lang/String;";

struct Worker {
    factory: RegisterValue,
    thread: Option<RegisterValue>,
}

#[derive(Default)]
pub(super) struct Tasks {
    workers: BTreeMap<usize, Worker>,
    pending: VecDeque<(RegisterValue, RegisterValue)>,
    pub current: Option<RegisterValue>,
}

pub(super) fn invoke(
    dex: &DexFile,
    resources: Option<&RuntimeResources>,
    depth: u8,
    state: &mut Execution,
    reference: &DexMethodReference,
    args: &[RegisterValue],
    opcode: u8,
) -> Option<BridgeResult> {
    use super::super::{
        OP_INVOKE_DIRECT, OP_INVOKE_DIRECT_RANGE, OP_INVOKE_INTERFACE, OP_INVOKE_INTERFACE_RANGE,
        OP_INVOKE_STATIC, OP_INVOKE_STATIC_RANGE, OP_INVOKE_VIRTUAL, OP_INVOKE_VIRTUAL_RANGE,
    };
    use RegisterValue::{Instance, String as Text};
    let params = reference.parameter_types.as_slice();
    let dynamic = matches!(
        opcode,
        OP_INVOKE_VIRTUAL
            | OP_INVOKE_VIRTUAL_RANGE
            | OP_INVOKE_INTERFACE
            | OP_INVOKE_INTERFACE_RANGE
    );
    match (
        reference.declaring_class.as_str(),
        reference.name.as_str(),
        reference.return_type.as_str(),
        args,
    ) {
        (
            "Ljava/util/concurrent/Executors;",
            "newSingleThreadExecutor",
            SERVICE,
            [factory @ Instance { class_name, .. }],
        ) if matches!(opcode, OP_INVOKE_STATIC | OP_INVOKE_STATIC_RANGE)
            && params == [FACTORY]
            && dex.is_subtype(class_name, FACTORY) =>
        {
            let executor = state.allocate(SERVICE);
            if let Instance { id, .. } = executor {
                state.app.tasks.workers.insert(
                    id,
                    Worker {
                        factory: factory.clone(),
                        thread: None,
                    },
                );
            }
            Some(Ok(Some(executor)))
        }
        (
            EXECUTOR | SERVICE,
            "execute",
            "V",
            [Instance { id, .. }, task @ Instance { class_name, .. }],
        ) if dynamic
            && params == [RUNNABLE]
            && dex.is_subtype(class_name, RUNNABLE)
            && state.app.tasks.workers.contains_key(id) =>
        {
            Some(enqueue(dex, resources, depth, state, *id, task))
        }
        (THREAD, "<init>", "V", [Instance { id, class_name }, task, Text(label)])
            if matches!(opcode, OP_INVOKE_DIRECT | OP_INVOKE_DIRECT_RANGE)
                && class_name == THREAD
                && params == [RUNNABLE, STRING] =>
        {
            state.objects[*id].items = vec![task.clone(), Text(label.clone())];
            Some(Ok(None))
        }
        (THREAD, "getName", STRING, [thread @ Instance { id, .. }])
            if dynamic && params.is_empty() && Some(thread) == state.app.tasks.current.as_ref() =>
        {
            Some(match state.objects[*id].items.as_slice() {
                [_, name @ Text(_)] => Ok(Some(name.clone())),
                _ => Err(InterpreterError::InvalidOperand),
            })
        }
        (THREAD, "getId", "J", [thread @ Instance { id, .. }])
            if dynamic && params.is_empty() && Some(thread) == state.app.tasks.current.as_ref() =>
        {
            Some(Ok(Some(RegisterValue::Wide(*id as i64 + 2))))
        }
        (EXECUTOR | SERVICE, _, _, _) => Some(Err(unsupported(reference, opcode))),
        _ => None,
    }
}

fn enqueue(
    dex: &DexFile,
    resources: Option<&RuntimeResources>,
    depth: u8,
    state: &mut Execution,
    id: usize,
    task: &RegisterValue,
) -> BridgeResult {
    let worker = &state.app.tasks.workers[&id];
    let thread = if let Some(thread) = &worker.thread {
        thread.clone()
    } else {
        let factory = worker.factory.clone();
        let RegisterValue::Instance { class_name, .. } = &factory else {
            return Err(InterpreterError::InvalidOperand);
        };
        let signature = DexMethodReference {
            declaring_class: FACTORY.into(),
            name: "newThread".into(),
            return_type: THREAD.into(),
            parameter_types: vec![RUNNABLE.into()],
        };
        let method = find_method(dex, class_name, &signature, false)
            .ok_or(InterpreterError::InvalidMethodReference)?;
        let Some(thread @ RegisterValue::Instance { id: thread_id, .. }) = execute_method(
            dex,
            method,
            depth + 1,
            &[factory, task.clone()],
            resources,
            state,
        )?
        else {
            return Err(InterpreterError::InvalidOperand);
        };
        let items = &state.objects[thread_id].items;
        if !matches!(&thread, RegisterValue::Instance { class_name, .. } if class_name == THREAD)
            || !matches!(items.as_slice(), [target, RegisterValue::String(_)] if target == task)
        {
            return Err(InterpreterError::InvalidOperand);
        }
        state.app.tasks.workers.get_mut(&id).unwrap().thread = Some(thread.clone());
        thread
    };
    state.app.tasks.pending.push_back((thread, task.clone()));
    Ok(None)
}

pub(super) fn drain(
    dex: &DexFile,
    resources: Option<&RuntimeResources>,
    state: &mut Execution,
    application_class: &str,
) -> Result<(), InterpreterError> {
    let signature = DexMethodReference {
        declaring_class: RUNNABLE.into(),
        name: "run".into(),
        return_type: "V".into(),
        parameter_types: vec![],
    };
    while let Some((thread, task)) = state.app.tasks.pending.pop_front() {
        let RegisterValue::Instance { class_name, .. } = &task else {
            return Err(InterpreterError::InvalidOperand);
        };
        let method = find_method(dex, class_name, &signature, false).ok_or_else(|| {
            super::entry_failure(
                application_class,
                "queuedTask",
                "unsupported_method",
                format!("{class_name}->run"),
            )
        })?;
        state.app.tasks.current = Some(thread);
        execute_method(dex, method, 0, &[task], resources, state)?;
        state.app.tasks.current = None;
    }
    Ok(())
}
