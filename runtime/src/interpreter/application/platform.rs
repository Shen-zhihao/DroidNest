// Selected platform methods used by Application startup. Guest library
// requests never reach a native loader or the host's reflection APIs.
use super::super::{
    OP_INVOKE_DIRECT, OP_INVOKE_DIRECT_RANGE, OP_INVOKE_INTERFACE, OP_INVOKE_INTERFACE_RANGE,
    OP_INVOKE_STATIC, OP_INVOKE_STATIC_RANGE, OP_INVOKE_VIRTUAL, OP_INVOKE_VIRTUAL_RANGE,
};
use super::{
    BridgeResult, CONFIG, Execution, InterpreterError, RegisterValue, STRING, unsupported,
};
use crate::{DexFile, DexMethodReference};

use RegisterValue::{Instance, Int};

pub(super) fn invoke(
    dex: &DexFile,
    state: &mut Execution,
    reference: &DexMethodReference,
    args: &[RegisterValue],
    opcode: u8,
) -> Option<BridgeResult> {
    let owner = reference.declaring_class.as_str();
    let name = reference.name.as_str();
    let result = reference.return_type.as_str();
    let params = reference.parameter_types.as_slice();
    let is_static = matches!(opcode, OP_INVOKE_STATIC | OP_INVOKE_STATIC_RANGE);
    let direct = matches!(opcode, OP_INVOKE_DIRECT | OP_INVOKE_DIRECT_RANGE);
    let dynamic = matches!(
        opcode,
        OP_INVOKE_VIRTUAL
            | OP_INVOKE_VIRTUAL_RANGE
            | OP_INVOKE_INTERFACE
            | OP_INVOKE_INTERFACE_RANGE
    );
    if is_static
        && owner == "Ljava/lang/System;"
        && matches!(name, "loadLibrary" | "load")
        && params == [STRING]
        && result == "V"
    {
        // Never forward a guest library request or expose an absolute load path.
        let library = match args {
            [RegisterValue::String(value)]
                if name == "loadLibrary"
                    && (1..=128).contains(&value.len())
                    && value.bytes().all(|b| {
                        b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'+')
                    }) =>
            {
                Some(value.to_string())
            }
            _ => None,
        };
        if let Some(name) = library.as_deref()
            && let Some(caller) = dex.method_reference(state.site.index)
            && caller.name == "<clinit>"
            && caller.parameter_types.is_empty()
            && caller.return_type == "V"
        {
            let class = &caller.declaring_class;
            if state.native_methods.is_none()
                && let Some(source) = &mut state.native_source
            {
                state.native_methods = source.bind(dex, class, name);
            }
            if state
                .native_methods
                .as_ref()
                .is_some_and(|methods| methods.owns(class, name))
            {
                return Some(Ok(None));
            }
        }
        return Some(Err(InterpreterError::NativeLibrary {
            caller: state.site.index,
            operation: format!("{owner}->{name}"),
            library,
        }));
    }
    if state.app.starting
        && direct
        && name == "<init>"
        && params.is_empty()
        && result == "V"
        && matches!(
            owner,
            "Ljava/util/LinkedHashMap;" | "Ljava/util/HashMap;" | "Ljava/util/ArrayList;"
        )
        && let [Instance { id, .. }] = args
    {
        state.objects[*id].items.clear();
        return Some(Ok(None));
    }
    const UPDATER: &str = "Ljava/util/concurrent/atomic/AtomicReferenceFieldUpdater;";
    if owner == UPDATER {
        const CLASS: &str = "Ljava/lang/Class;";
        const OBJECT: &str = "Ljava/lang/Object;";
        match (name, args) {
            (
                "newUpdater",
                [
                    RegisterValue::Class(class),
                    RegisterValue::Class(ty),
                    RegisterValue::String(field),
                ],
            ) if is_static && params == [CLASS, CLASS, STRING] && result == UPDATER => {
                return Some(
                    dex.volatile_reference(class, ty, field)
                        .map(|idx| Some(RegisterValue::FieldUpdater(idx)))
                        .ok_or(InterpreterError::InvalidOperand),
                );
            }
            (
                "get",
                [
                    RegisterValue::FieldUpdater(idx),
                    Instance { class_name, id },
                ],
            ) if dynamic
                && params == [OBJECT]
                && result == OBJECT
                && dex
                    .field_reference(*idx)
                    .is_some_and(|field| dex.is_subtype(class_name, &field.declaring_class)) =>
            {
                return Some(Ok(Some(
                    state.objects[*id]
                        .fields
                        .get(idx)
                        .cloned()
                        .unwrap_or(Int(0)),
                )));
            }
            _ => return Some(Err(unsupported(reference, opcode))),
        }
    }
    if state.app.starting {
        const REFERENCE: &str = "Ljava/util/concurrent/atomic/AtomicReference;";
        const OBJECT: &str = "Ljava/lang/Object;";
        const THREAD: &str = "Ljava/lang/Thread;";
        const LOOPER: &str = "Landroid/os/Looper;";
        match (owner, name, result, args) {
            ("Ljava/util/Date;", "<init>", "V", [Instance { id, .. }])
                if direct && params.is_empty() =>
            {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .ok()?
                    .as_millis() as i64;
                state.objects[*id].items = vec![RegisterValue::Wide(now)];
                return Some(Ok(None));
            }
            ("Ljava/util/Date;", "getTime", "J", [Instance { id, .. }])
                if dynamic && params.is_empty() =>
            {
                return Some(
                    state.objects[*id]
                        .items
                        .first()
                        .cloned()
                        .map(Some)
                        .ok_or(InterpreterError::InvalidOperand),
                );
            }
            (
                "Ljava/lang/Enum;",
                "<init>",
                "V",
                [
                    Instance { id, .. },
                    RegisterValue::String(label),
                    Int(ordinal),
                ],
            ) if direct && params == [STRING, "I"] => {
                state.objects[*id].items =
                    vec![RegisterValue::String(label.clone()), Int(*ordinal)];
                return Some(Ok(None));
            }
            ("Ljava/lang/Enum;", op @ ("ordinal" | "name"), _, [Instance { id, .. }])
                if dynamic && params.is_empty() =>
            {
                return Some(
                    state.objects[*id]
                        .items
                        .get(usize::from(op == "ordinal"))
                        .cloned()
                        .map(Some)
                        .ok_or(InterpreterError::InvalidOperand),
                );
            }
            // Android's scheduled executor has this method. Only resolve
            // metadata for a boolean parameter. Host reflection is unavailable.
            (
                "Ljava/lang/Class;",
                "getMethod",
                "Ljava/lang/reflect/Method;",
                [
                    RegisterValue::Class(target),
                    RegisterValue::String(method),
                    Instance { id, class_name },
                ],
            ) if dynamic
                && params == [STRING, "[Ljava/lang/Class;"]
                && target == "Ljava/util/concurrent/ScheduledThreadPoolExecutor;"
                && method.as_ref() == "setRemoveOnCancelPolicy"
                && class_name == "[Ljava/lang/Class;"
                && state.objects[*id].items == [RegisterValue::Class("Z".to_string())] =>
            {
                return Some(Ok(Some(state.allocate(result))));
            }
            (REFERENCE, "<init>", "V", [Instance { id, .. }, value])
                if direct && params == [OBJECT] =>
            {
                state.objects[*id].items = vec![value.clone()];
                return Some(Ok(None));
            }
            (REFERENCE, "get", OBJECT, [Instance { id, .. }]) if dynamic && params.is_empty() => {
                return Some(Ok(Some(
                    state.objects[*id].items.first().cloned().unwrap_or(Int(0)),
                )));
            }
            (
                "Ljava/util/concurrent/atomic/AtomicInteger;",
                "<init>",
                "V",
                [Instance { id, .. }, Int(value)],
            ) if direct && params == ["I"] => {
                state.objects[*id].items = vec![Int(*value)];
                return Some(Ok(None));
            }
            (LOOPER, "getMainLooper", LOOPER, []) if is_static => {
                if state.app.main_looper.is_none() {
                    state.app.main_looper = Some(state.allocate(LOOPER));
                }
                return Some(Ok(state.app.main_looper.clone()));
            }
            (THREAD, "currentThread", THREAD, []) if is_static => {
                return Some(Ok(Some(
                    state
                        .app
                        .tasks
                        .current
                        .clone()
                        .unwrap_or_else(|| state.main_thread()),
                )));
            }
            (LOOPER, "getThread", THREAD, [looper])
                if dynamic && Some(looper) == state.app.main_looper.as_ref() =>
            {
                return Some(Ok(Some(state.main_thread())));
            }
            (THREAD, "getId", "J", [thread])
                if dynamic && Some(thread) == state.app.main_thread.as_ref() =>
            {
                return Some(Ok(Some(RegisterValue::Wide(1))));
            }
            (
                "Ljava/lang/Long;",
                "numberOfTrailingZeros",
                "I",
                [RegisterValue::Wide(bits), RegisterValue::WideHigh],
            ) if is_static && params == ["J"] => {
                return Some(Ok(Some(Int(bits.trailing_zeros() as i32))));
            }
            (OBJECT, "getClass", "Ljava/lang/Class;", [Instance { class_name, .. }]) if dynamic => {
                return Some(Ok(Some(RegisterValue::Class(class_name.clone()))));
            }
            _ => {}
        }
    }
    const LOCALE: &str = "Ljava/util/Locale;";
    match (owner, name, result, args) {
        (LOCALE, "forLanguageTag", LOCALE, [RegisterValue::String(tag)])
            if is_static && params == [STRING] =>
        {
            return Some(Ok(Some(RegisterValue::Locale(tag.to_string()))));
        }
        (LOCALE, "getLanguage", STRING, [RegisterValue::Locale(tag)])
            if dynamic && params.is_empty() =>
        {
            let language = tag
                .split('-')
                .next()
                .unwrap_or_default()
                .to_ascii_lowercase();
            let valid = (2..=8).contains(&language.len())
                && language.bytes().all(|b| b.is_ascii_alphabetic())
                && language != "und";
            return Some(Ok(Some(RegisterValue::String(if valid {
                language.into()
            } else {
                "".into()
            }))));
        }
        (LOCALE, "toLanguageTag", STRING, [RegisterValue::Locale(tag)])
            if dynamic && params.is_empty() =>
        {
            return Some(Ok(Some(RegisterValue::String(if tag.is_empty() {
                "und".into()
            } else {
                tag.as_str().into()
            }))));
        }
        (CONFIG, "<init>", "V", [Instance { id, class_name }])
            if direct && params.is_empty() && class_name == CONFIG =>
        {
            state.objects[*id].locale = None;
            return Some(Ok(None));
        }
        (CONFIG, "setLocale", "V", [Instance { id, class_name }, RegisterValue::Locale(tag)])
            if dynamic && params == [LOCALE] && class_name == CONFIG =>
        {
            state.objects[*id].locale = Some(tag.clone());
            return Some(Ok(None));
        }
        _ => {}
    }
    None
}

impl Execution {
    fn main_thread(&mut self) -> RegisterValue {
        if let Some(thread) = &self.app.main_thread {
            return thread.clone();
        }
        let thread = self.allocate("Ljava/lang/Thread;");
        self.app.main_thread = Some(thread.clone());
        thread
    }
}
