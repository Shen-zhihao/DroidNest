mod platform;
mod preferences;
mod tasks;
// One Application and one heap per APK launch, including Activity redirects.
use super::{
    ActivityExecution, Execution, InterpreterError, OP_INVOKE_DIRECT, OP_INVOKE_DIRECT_RANGE,
    OP_INVOKE_INTERFACE, OP_INVOKE_INTERFACE_RANGE, OP_INVOKE_SUPER, OP_INVOKE_SUPER_RANGE,
    OP_INVOKE_VIRTUAL, OP_INVOKE_VIRTUAL_RANGE, RegisterValue, execute_method, lookup_method,
    run_activity, unsupported,
};
use crate::{DexFile, DexMethodReference, LoadedActivity, RuntimeResources};
use serde::{Deserialize, Serialize};

use RegisterValue::{Instance, Int};
const CONFIG: &str = "Landroid/content/res/Configuration;";
const APPLICATION: &str = "Landroid/app/Application;";
const CONTEXT: &str = "Landroid/content/Context;";
const WRAPPER: &str = "Landroid/content/ContextWrapper;";
const ACTIVITY: &str = "Landroid/app/Activity;";
const STRING: &str = "Ljava/lang/String;";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplicationFailure {
    pub class_name: String,
    pub phase: String,
    pub cause: String,
    pub operation: String,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub library: Option<String>,
    pub method: Option<String>,
    pub program_counter: Option<usize>,
    pub opcode: Option<u8>,
    pub depth: Option<u8>,
}

#[derive(Default)]
pub(super) struct AppState {
    pub starting: bool,
    pub suspended_frames: u8,
    tasks: tasks::Tasks,
    package_name: std::sync::Arc<str>,
    preferences: preferences::Preferences,
    main_thread: Option<RegisterValue>,
    main_looper: Option<RegisterValue>,
    pub(super) application: Option<RegisterValue>,
    base: Option<RegisterValue>,
    activity_base: Option<RegisterValue>,
}

/// Execute the manifest Application and launcher in one bounded pass. The
/// lower-level interpret_activity_on_create APIs intentionally run one method.
pub fn launch_apk(
    loaded: &LoadedActivity,
) -> Result<(String, ActivityExecution), InterpreterError> {
    begin_launch(loaded, &mut Execution::default())
}

/// Only interactive launches need to retain the guest heap after the first frame.
pub struct ActivitySession<'a> {
    loaded: &'a LoadedActivity,
    state: Option<Box<Execution>>,
    pinned: usize,
    jni_calls: u32,
}

impl<'a> ActivitySession<'a> {
    pub fn start(
        loaded: &'a LoadedActivity,
    ) -> Result<(Self, String, ActivityExecution), InterpreterError> {
        Self::start_with_probe(loaded, &mut None)
    }

    /// Match libraries against the same open archive as the DEX. On failure
    /// return the probe to the caller for optional read-only diagnostics.
    pub fn start_with_probe(
        loaded: &'a LoadedActivity,
        probe: &mut Option<crate::NativeProbe>,
    ) -> Result<(Self, String, ActivityExecution), InterpreterError> {
        let mut state = Box::<Execution>::default();
        state.native_source = probe.take().map(Box::new);
        let result = begin_launch(loaded, &mut state);
        if result.is_err() {
            *probe = state.native_source.take().map(|p| *p);
        } else if state.native_methods.is_some() {
            state.native_source = None;
        }
        let (name, execution) = result?;
        state.pinned_array_slots = state.array_slots;
        let active = !execution.root_view.is_diagnostic()
            && (state.widgets.has_actions() || state.interactions.active());
        Ok((
            Self {
                loaded,
                pinned: state.objects.len(),
                jni_calls: state.jni_calls,
                state: active.then_some(state),
            },
            name,
            execution,
        ))
    }

    /// Successful guest JNI calls in the most recent launch or click.
    pub fn interpreted_jni_calls(&self) -> Option<u32> {
        (self.jni_calls != 0).then_some(self.jni_calls)
    }

    pub fn click(&mut self, target: u32) -> Result<Option<crate::BasicView>, InterpreterError> {
        self.jni_calls = 0;
        let Some(mut state) = self.state.take() else {
            return Ok(None);
        };
        state.spent = 0;
        state.jni_calls = 0;
        // A failed callback may have partially mutated guest objects. Retire
        // the heap on failure rather than publishing or replaying those writes.
        let update = if state.interactions.active() {
            super::composition::interaction::click(&mut state, self.loaded, target)?
        } else {
            super::widgets::click(&mut state, self.loaded, target)?
        };
        // A listener may initialize a native helper on first use. Its
        // validated bindings outlive the archive but never the session.
        if state.native_methods.is_some() {
            state.native_source = None;
        }
        self.jni_calls = state.jni_calls;
        if update.is_none() || state.widgets.has_actions() || state.interactions.active() {
            if update.is_some() {
                state.finish_event(self.pinned);
            }
            self.state = Some(state);
        }
        Ok(update)
    }
}

fn begin_launch(
    loaded: &LoadedActivity,
    state: &mut Execution,
) -> Result<(String, ActivityExecution), InterpreterError> {
    start(loaded, state)?;
    let mut name = loaded.class_name.clone();
    for redirects in 0..=4 {
        state.app.activity_base = Some(state.allocate(CONTEXT));
        let result = run_activity(&loaded.dex, &name, loaded.resources.as_ref(), state)?;
        match result.next_activity_class.as_ref() {
            Some(next) if redirects < 4 => name = next.clone(),
            Some(_) => return Err(InterpreterError::ExecutionLimit),
            None => return Ok((name, result)),
        }
    }
    Err(InterpreterError::ExecutionLimit)
}

// An Application must inherit the framework class through its superclasses.
// Interfaces are relevant to callbacks but cannot supply the Context base.
fn extends_application<'a>(dex: &'a DexFile, mut name: &'a str) -> bool {
    for _ in 0..64 {
        if name == APPLICATION {
            return true;
        }
        let Some(class) = dex.find_class(name) else {
            return false;
        };
        let Some(parent) = class.superclass.as_deref() else {
            return false;
        };
        if class.access_flags & 0x200 != 0 {
            return false;
        }
        name = parent;
    }
    false
}

fn entry_failure(class: &str, phase: &str, cause: &str, operation: String) -> InterpreterError {
    InterpreterError::Startup(Box::new(ApplicationFailure {
        class_name: class.to_owned(),
        phase: phase.into(),
        cause: cause.into(),
        method: operation.contains("->").then(|| operation.clone()),
        operation,
        library: None,
        program_counter: None,
        opcode: None,
        depth: None,
    }))
}

fn start(loaded: &LoadedActivity, state: &mut Execution) -> Result<(), InterpreterError> {
    let class = &loaded.application_class;
    let owner = format!("L{};", class.replace('.', "/"));
    let dex = &loaded.dex;
    let resources = loaded.resources.as_ref();
    state.app.package_name = loaded.package_name.as_str().into();
    let instance = state.allocate(&owner);
    let base = state.allocate(CONTEXT);
    state.app.application = Some(instance.clone());
    if owner == APPLICATION {
        state.app.base = Some(base);
        return Ok(());
    }
    let Some(definition) = dex.find_class(&owner) else {
        return Err(entry_failure(
            class,
            "resolve",
            "application_class_missing",
            owner,
        ));
    };
    if !extends_application(dex, &owner) || definition.access_flags & 0x600 != 0 {
        return Err(entry_failure(
            class,
            "resolve",
            "invalid_application_class",
            owner,
        ));
    }
    state.app.starting = true;
    let mut phase = "classInitializer";
    let init = (|| {
        initialize_class(dex, &owner, resources, state, 0)?;
        for name in ["<init>", "attachBaseContext", "onCreate"] {
            phase = name;
            let attach = name == "attachBaseContext";
            let reference = DexMethodReference {
                declaring_class: owner.clone(),
                name: name.into(),
                parameter_types: if attach { vec![CONTEXT.into()] } else { vec![] },
                return_type: "V".into(),
            };
            if let Some(method) = lookup_method(dex, &owner, &reference, false) {
                if method.code.is_none() || method.access_flags & 0x502 != 0 {
                    return Err(entry_failure(
                        class,
                        name,
                        "unsupported_method",
                        format!("{}->{name}", method.declaring_class),
                    ));
                }
                let args = [instance.clone(), base.clone()];
                execute_method(
                    dex,
                    method,
                    0,
                    &args[..if attach { 2 } else { 1 }],
                    resources,
                    state,
                )?;
            } else if name == "<init>" {
                return Err(entry_failure(
                    class,
                    name,
                    "application_constructor_missing",
                    owner.clone(),
                ));
            } else if attach {
                state.app.base = Some(base.clone());
            }
            if attach && state.app.base.is_none() {
                return Err(entry_failure(
                    class,
                    name,
                    "base_context_missing",
                    owner.clone(),
                ));
            }
        }
        phase = "queuedTask";
        tasks::drain(dex, resources, state, class)
    })();
    state.app.starting = false;
    match init {
        Ok(()) => Ok(()),
        Err(error @ InterpreterError::Startup(_)) => Err(error),
        Err(error) => {
            let site = state.site;
            let method = dex
                .method_reference(site.index)
                .map(|r| format!("{}->{}", r.declaring_class, r.name));
            let library = match &error {
                InterpreterError::NativeLibrary { library, .. } => library.clone(),
                _ => None,
            };
            let operation = match &error {
                InterpreterError::NativeLibrary { operation, .. }
                | InterpreterError::InvalidJniCall(operation)
                | InterpreterError::InvalidCallArgument(operation) => operation.clone(),
                InterpreterError::UnsupportedMethod {
                    class_name,
                    method_name,
                    ..
                } => format!("{class_name}->{method_name}"),
                _ => method.clone().unwrap_or_else(|| owner.clone()),
            };
            Err(InterpreterError::Startup(Box::new(ApplicationFailure {
                class_name: class.clone(),
                phase: phase.into(),
                cause: error.code().into(),
                operation,
                method,
                library,
                program_counter: (!site.at_entry).then_some(site.pc),
                opcode: (!site.at_entry).then_some(site.opcode),
                depth: (!site.at_entry).then_some(site.depth),
            })))
        }
    }
}

pub(super) fn initialize_class(
    dex: &DexFile,
    owner: &str,
    resources: Option<&RuntimeResources>,
    state: &mut Execution,
    depth: u8,
) -> Result<(), InterpreterError> {
    // Walking a superclass with no initializer is metadata lookup, not a call frame.
    let mut hierarchy = Vec::new();
    let mut current = owner;
    while !state.initialized.contains(current) {
        let Some(class) = dex.find_class(current) else {
            break;
        };
        if hierarchy.len() >= 64 || hierarchy.contains(&current) {
            return Err(InterpreterError::InvalidMethodReference);
        }
        hierarchy.push(current);
        let Some(parent) = class.superclass.as_deref() else {
            break;
        };
        current = parent;
    }
    // Mark the complete chain before calling the superclass. In this single
    // execution thread a reentrant access observes the partial state. Any
    // failed initializer ends the launch, so no failed class can be reused.
    state
        .initialized
        .extend(hierarchy.iter().map(|name| (*name).to_owned()));
    for current in hierarchy.into_iter().rev() {
        if let Some(init) = dex
            .find_class(current)
            .and_then(|c| c.find_method("<clinit>"))
        {
            let site = state.site;
            state.site = super::Site::entry(init);
            if init.access_flags & 8 == 0
                || !dex
                    .method_reference(init.method_index)
                    .is_some_and(|method| {
                        method.parameter_types.is_empty() && method.return_type == "V"
                    })
            {
                return Err(InterpreterError::InvalidMethodReference);
            }
            // Class activation is implicit. Its method calls have their own
            // recursion limit, sharing the launch budget and total stack cap.
            state.app.suspended_frames += depth;
            let result = execute_method(dex, init, 0, &[], resources, state);
            state.app.suspended_frames -= depth;
            result?;
            state.site = site;
        }
    }
    Ok(())
}

type BridgeResult = Result<Option<RegisterValue>, InterpreterError>;

pub(super) fn is_context_method(name: &str) -> bool {
    matches!(
        name,
        "getApplication"
            | "getBaseContext"
            | "getPackageName"
            | "getSharedPreferences"
            | "createConfigurationContext"
            | "getApplicationContext"
    )
}

pub(super) fn invoke(
    dex: &DexFile,
    resources: Option<&RuntimeResources>,
    call_depth: u8,
    state: &mut Execution,
    reference: &DexMethodReference,
    args: &[RegisterValue],
    opcode: u8,
) -> Option<BridgeResult> {
    if state.app.starting
        && let Some(result) =
            tasks::invoke(dex, resources, call_depth, state, reference, args, opcode)
    {
        return Some(result);
    }
    if let Some(result) = platform::invoke(dex, state, reference, args, opcode) {
        return Some(result);
    }
    let owner = reference.declaring_class.as_str();
    let name = reference.name.as_str();
    let result = reference.return_type.as_str();
    let params = reference.parameter_types.as_slice();
    let is_super = matches!(opcode, OP_INVOKE_SUPER | OP_INVOKE_SUPER_RANGE);
    let direct = matches!(opcode, OP_INVOKE_DIRECT | OP_INVOKE_DIRECT_RANGE);
    let dynamic = matches!(
        opcode,
        OP_INVOKE_VIRTUAL
            | OP_INVOKE_VIRTUAL_RANGE
            | OP_INVOKE_INTERFACE
            | OP_INVOKE_INTERFACE_RANGE
    );
    let app = &mut state.app;
    let instance = app.application.as_ref()?;
    if dynamic
        && matches!(
            owner,
            preferences::FILE | "Landroid/content/SharedPreferences$Editor;"
        )
    {
        return Some(
            app.preferences
                .invoke(owner, name, params, result, args)
                .unwrap_or_else(|| Err(unsupported(reference, opcode))),
        );
    }

    let receiver = args.first()?;
    if receiver == instance && app.starting {
        let framework_super = is_super
            && (owner == APPLICATION
                || (matches!(name, "attachBaseContext" | "onCreate")
                    && extends_application(dex, owner)
                    && lookup_method(dex, owner, reference, false).is_none()));
        if ((owner == APPLICATION && direct && name == "<init>")
            || (framework_super && name == "onCreate"))
            && result == "V"
            && params.is_empty()
        {
            return Some(Ok(None));
        }
        if is_super
            && (owner == WRAPPER || framework_super)
            && name == "attachBaseContext"
            && params == [CONTEXT]
            && result == "V"
        {
            let [_, context @ Instance { class_name, .. }] = args else {
                return Some(Err(InterpreterError::InvalidOperand));
            };
            if app.base.is_some() || (class_name != CONTEXT && !dex.is_subtype(class_name, CONTEXT))
            {
                return Some(Err(InterpreterError::InvalidOperand));
            }
            app.base = Some(context.clone());
            return Some(Ok(None));
        }
    }
    let inherited_context = receiver == instance
        && is_context_method(name)
        && extends_application(dex, owner)
        && matches!(receiver, Instance {class_name, ..} if dex.is_subtype(class_name,owner));
    if !(dynamic
        || (is_super
            && is_context_method(name)
            && (matches!(owner, WRAPPER | CONTEXT | APPLICATION | ACTIVITY)
                || (inherited_context && lookup_method(dex, owner, reference, false).is_none()))))
    {
        return None;
    }
    let activity = state.activity.as_ref() == Some(receiver);
    let context = receiver == instance
        || activity
        || Some(receiver) == app.base.as_ref()
        || matches!(receiver, Instance { class_name, .. } if class_name == CONTEXT);
    if !context {
        return None;
    }
    let Instance { class_name, .. } = receiver else {
        return None;
    };
    if owner != class_name
        && !inherited_context
        && !matches!(
            owner,
            APPLICATION | WRAPPER | CONTEXT | ACTIVITY | "Landroidx/activity/ComponentActivity;"
        )
    {
        return None;
    }
    if receiver == instance
        && app.base.is_none()
        && matches!(
            name,
            "getApplicationContext"
                | "getPackageName"
                | "getSharedPreferences"
                | "createConfigurationContext"
        )
    {
        return Some(Err(InterpreterError::InvalidOperand));
    }
    match (name, result, args) {
        ("createConfigurationContext", CONTEXT, [_, Instance { class_name, id }])
            if class_name == CONFIG && params == [CONFIG] =>
        {
            let locale = state.objects[*id].locale.clone();
            let context = state.allocate(CONTEXT);
            if let Instance { id, .. } = context {
                state.objects[id].locale = locale;
            }
            Some(Ok(Some(context)))
        }
        ("getSharedPreferences", preferences::FILE, [_, RegisterValue::String(file), Int(0)])
            if params == [STRING, "I"] =>
        {
            Some(Ok(Some(RegisterValue::Preferences(file.to_string()))))
        }
        ("getSharedPreferences", _, _) => Some(Err(unsupported(reference, opcode))),
        ("getApplication", APPLICATION, [_]) if activity => Some(Ok(Some(instance.clone()))),
        ("getApplicationContext", CONTEXT, [_]) => Some(Ok(Some(instance.clone()))),
        ("getBaseContext", CONTEXT, [_]) if activity => Some(Ok(app.activity_base.clone())),
        ("getBaseContext", CONTEXT, [_]) if receiver == instance => {
            Some(Ok(Some(app.base.clone().unwrap_or(Int(0)))))
        }
        ("getPackageName", STRING, [_]) => {
            Some(Ok(Some(RegisterValue::String(app.package_name.clone()))))
        }
        _ => None,
    }
}
