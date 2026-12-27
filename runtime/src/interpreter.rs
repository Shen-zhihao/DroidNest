mod application;
pub use application::{ActivitySession, ApplicationFailure, launch_apk};
mod composition;
mod event_heap;
mod numeric;
mod widgets;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;

use crate::dex::{DexCode, DexFile, DexMethod, DexMethodReference};
use crate::layout::inflate_layout;
use crate::resources::RuntimeResources;
use crate::view::BasicView;

const OP_NOP: u8 = 0x00;
const OP_MOVE: u8 = 0x01;
const OP_MOVE_FROM16: u8 = 0x02;
const OP_MOVE_16: u8 = 0x03;
const OP_MOVE_OBJECT: u8 = 0x07;
const OP_MOVE_OBJECT_FROM16: u8 = 0x08;
const OP_MOVE_OBJECT_16: u8 = 0x09;
const OP_MOVE_RESULT: u8 = 0x0a;
const OP_MOVE_RESULT_WIDE: u8 = 0x0b;
const OP_MOVE_RESULT_OBJECT: u8 = 0x0c;
const OP_MOVE_EXCEPTION: u8 = 0x0d;
const OP_RETURN_VOID: u8 = 0x0e;
const OP_RETURN: u8 = 0x0f;
const OP_RETURN_WIDE: u8 = 0x10;
const OP_RETURN_OBJECT: u8 = 0x11;
const OP_CONST_4: u8 = 0x12;
const OP_CONST_16: u8 = 0x13;
const OP_CONST: u8 = 0x14;
const OP_CONST_HIGH16: u8 = 0x15;
const OP_CONST_STRING: u8 = 0x1a;
const OP_CONST_STRING_JUMBO: u8 = 0x1b;
const OP_CONST_CLASS: u8 = 0x1c;
const OP_NEW_INSTANCE: u8 = 0x22;
const OP_CHECK_CAST: u8 = 0x1f;
const OP_INSTANCE_OF: u8 = 0x20;
const OP_ARRAY_LENGTH: u8 = 0x21;
const OP_MONITOR_ENTER: u8 = 0x1d;
const OP_MONITOR_EXIT: u8 = 0x1e;
const OP_AGET_START: u8 = 0x44;
const OP_AGET_END: u8 = 0x4a;
const OP_APUT_END: u8 = 0x51;
const OP_IGET_START: u8 = 0x52;
const OP_IGET_END: u8 = 0x58;
const OP_IPUT_END: u8 = 0x5f;
const OP_SPUT_START: u8 = 0x67;
const OP_SPUT_END: u8 = 0x6d;
const OP_GOTO: u8 = 0x28;
const OP_GOTO_16: u8 = 0x29;
const OP_GOTO_32: u8 = 0x2a;
const OP_PACKED_SWITCH: u8 = 0x2b;
const OP_SPARSE_SWITCH: u8 = 0x2c;
const OP_IF_EQZ: u8 = 0x38;
const OP_IF_NEZ: u8 = 0x39;
const OP_IF_LTZ: u8 = 0x3a;
const OP_IF_GEZ: u8 = 0x3b;
const OP_IF_GTZ: u8 = 0x3c;
const OP_IF_LEZ: u8 = 0x3d;
const OP_IF_EQ: u8 = 0x32;
const OP_IF_NE: u8 = 0x33;
const OP_IF_LT: u8 = 0x34;
const OP_IF_GE: u8 = 0x35;
const OP_IF_GT: u8 = 0x36;
const OP_IF_LE: u8 = 0x37;
const OP_SGET: u8 = 0x60;
const OP_SGET_OBJECT: u8 = 0x62;
const OP_INVOKE_DIRECT: u8 = 0x70;
const OP_INVOKE_SUPER: u8 = 0x6f;
const OP_INVOKE_VIRTUAL: u8 = 0x6e;
const OP_INVOKE_STATIC: u8 = 0x71;
const OP_INVOKE_INTERFACE: u8 = 0x72;
const OP_INVOKE_VIRTUAL_RANGE: u8 = 0x74;
const OP_INVOKE_SUPER_RANGE: u8 = 0x75;
const OP_INVOKE_DIRECT_RANGE: u8 = 0x76;
const OP_INVOKE_STATIC_RANGE: u8 = 0x77;
const OP_INVOKE_INTERFACE_RANGE: u8 = 0x78;

const VIEW_FACTORY_CLASS: &str = "Lcom/droidnest/runtime/ViewFactory;";
const MAX_EXECUTION_INSTRUCTIONS: u32 = 100_000;
const MAX_HEAP_OBJECTS: usize = 100_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecutionContext {
    method: String,
    program_counter: usize,
    opcode: u8,
    depth: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InterpreterError {
    InvalidRegister,
    InvalidRegisterAt {
        index: usize,
        size: usize,
        context: Option<ExecutionContext>,
    },
    InvalidInstruction,
    InvalidOperand,
    InvalidJniCall(String),
    InvalidCallArgument(String),
    DivisionByZero,
    InvalidConstant,
    InvalidMethodReference,
    ExecutionLimit,
    UnsupportedOpcode {
        opcode: u8,
        program_counter: usize,
    },
    UnsupportedMethod {
        native: bool,
        class_name: String,
        method_name: String,
        opcode: u8,
    },
    ApplicationUnavailable(String),
    NativeLibrary {
        caller: u32,
        operation: String,
        library: Option<String>,
    },
    Startup(Box<ApplicationFailure>),
    InvalidViewArgument,
    ViewMissing,
}

impl InterpreterError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidRegister => "invalid_register",
            Self::InvalidRegisterAt { .. } => "invalid_register",
            Self::InvalidInstruction => "invalid_instruction",
            Self::InvalidOperand | Self::InvalidCallArgument(_) => "invalid_operand",
            Self::InvalidJniCall(_) => "invalid_jni_call",
            Self::DivisionByZero => "division_by_zero",
            Self::InvalidConstant => "invalid_constant",
            Self::InvalidMethodReference => "invalid_method_reference",
            Self::ExecutionLimit => "execution_limit",
            Self::UnsupportedOpcode { .. } => "unsupported_opcode",
            Self::UnsupportedMethod { .. } => "unsupported_method",
            Self::Startup(failure) => match failure.cause.as_str() {
                "execution_limit" => "execution_limit",
                "application_class_missing" => "application_class_missing",
                _ => "application_startup_failed",
            },
            Self::NativeLibrary { .. } => "native_library_unsupported",
            Self::ApplicationUnavailable(_) => "application_unavailable",
            Self::InvalidViewArgument => "invalid_view_argument",
            Self::ViewMissing => "view_missing",
        }
    }
}

impl fmt::Display for InterpreterError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidRegister => {
                write!(formatter, "DEX instruction refers to an invalid register")
            }
            Self::InvalidRegisterAt {
                index,
                size,
                context: Some(context),
            } => write!(
                formatter,
                "DEX instruction refers to register v{index}, but the method has {size} registers in {} at pc {} opcode 0x{:02x}",
                context.method, context.program_counter, context.opcode
            ),
            Self::InvalidRegisterAt { index, size, .. } => write!(
                formatter,
                "DEX instruction refers to register v{index}, but the method has {size} registers"
            ),
            Self::InvalidInstruction => write!(formatter, "invalid or truncated DEX instruction"),
            Self::InvalidCallArgument(operation) => {
                write!(formatter, "invalid argument type for {operation}")
            }
            Self::InvalidJniCall(_) => write!(
                formatter,
                "unsupported JNI argument, reference or string range"
            ),
            Self::InvalidOperand => write!(formatter, "DEX operand has an unexpected type"),
            Self::DivisionByZero => write!(formatter, "integer division by zero"),
            Self::InvalidConstant => write!(formatter, "DEX constant is invalid"),
            Self::InvalidMethodReference => write!(formatter, "DEX method reference is invalid"),
            Self::ExecutionLimit => {
                write!(formatter, "DEX execution exceeded the instruction limit")
            }
            Self::UnsupportedOpcode {
                opcode,
                program_counter,
            } => write!(
                formatter,
                "DEX opcode 0x{opcode:02x} at {program_counter} is not supported"
            ),
            Self::UnsupportedMethod {
                class_name,
                method_name,
                opcode,
                ..
            } => write!(
                formatter,
                "method {class_name}->{method_name} from opcode 0x{opcode:02x} is not supported by the minimal runtime"
            ),
            Self::Startup(failure) => write!(
                formatter,
                "{} failed during {} at {} ({})",
                failure.class_name, failure.phase, failure.operation, failure.cause
            ),
            Self::NativeLibrary { operation, .. } => write!(
                formatter,
                "native library loading is unavailable at {operation}"
            ),
            Self::ApplicationUnavailable(field) => {
                write!(formatter, "Application.onCreate 尚未初始化 {field}")
            }
            Self::InvalidViewArgument => write!(formatter, "view bridge arguments are invalid"),
            Self::ViewMissing => write!(formatter, "Activity did not produce a root View"),
        }
    }
}

impl std::error::Error for InterpreterError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActivityExecution {
    pub root_view: BasicView,
    pub executed_instructions: u32,
    pub next_activity_class: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum RegisterValue {
    // Only an untyped DEX constant zero may stand for either kind of value.
    Zero,
    Null,
    Int(i32),
    Wide(i64),
    WideHigh,
    Composer,
    DecorView,
    BoxedInt(i32),
    BoxedBoolean(bool),
    MutableState(usize),
    Preferences(String),
    PreferenceEditor(usize),
    FieldUpdater(u32),
    Locale(String),
    EmptySlot,
    Policy(crate::compose::Container, u32),
    Spacing(u32),
    Modifier(crate::LayoutParams),
    SetModifier,
    Constructor,
    SetPolicy,
    Property,
    String(Arc<str>),
    Class(String),
    Instance { class_name: String, id: usize },

    Intent { target_class: Option<String> },
    Object,
}

pub fn interpret_activity_on_create(
    dex: &DexFile,
    activity_class_name: &str,
) -> Result<ActivityExecution, InterpreterError> {
    interpret_activity_on_create_with_resources(dex, activity_class_name, None)
}

pub fn interpret_activity_on_create_with_resources(
    dex: &DexFile,
    activity_class_name: &str,
    resources: Option<&RuntimeResources>,
) -> Result<ActivityExecution, InterpreterError> {
    let mut state = Execution::default();
    run_activity(dex, activity_class_name, resources, &mut state)
}

fn run_activity(
    dex: &DexFile,
    activity_class_name: &str,
    resources: Option<&RuntimeResources>,
    state: &mut Execution,
) -> Result<ActivityExecution, InterpreterError> {
    state.widgets.root = None;
    state.interactions.clear_content();
    state.activity = None;
    state.attached = None;
    state.next_activity_class = None;
    state.root_view = None;
    let class_descriptor = format!("L{};", activity_class_name.replace('.', "/"));
    let class = dex
        .find_class(&class_descriptor)
        .ok_or(InterpreterError::InvalidMethodReference)?;
    if state.app.application.is_some() {
        application::initialize_class(dex, &class_descriptor, resources, state, 0)?;
    }
    let Some(method) = class.find_method("onCreate") else {
        return Ok(ActivityExecution {
            root_view: BasicView::diagnostic(
                "Activity 已启动",
                format!("{activity_class_name} 没有可执行的 onCreate。"),
            ),
            executed_instructions: 0,
            next_activity_class: None,
        });
    };
    let Some(code) = method.code.as_ref() else {
        return Ok(ActivityExecution {
            root_view: BasicView::diagnostic(
                "Activity 已启动",
                format!("{activity_class_name} 的 onCreate 没有可执行代码。"),
            ),
            executed_instructions: 0,
            next_activity_class: None,
        });
    };

    let mut parameters = vec![RegisterValue::Int(0); usize::from(code.ins_size)];
    if !parameters.is_empty() {
        parameters[0] = state.allocate(&class_descriptor);
        state.activity = Some(parameters[0].clone());
    }
    let result = execute_method(dex, method, 0, &parameters, resources, state);
    let root_view = match result {
        Err(error) => {
            let site = state.site;
            let reference = dex
                .method_reference(site.index)
                .ok_or(InterpreterError::InvalidMethodReference)?;
            let method = format!("{}->{}", reference.declaring_class, reference.name);
            let error = match error {
                InterpreterError::InvalidRegisterAt { index, size, .. } => {
                    InterpreterError::InvalidRegisterAt {
                        index,
                        size,
                        context: Some(ExecutionContext {
                            method: method.clone(),
                            program_counter: site.pc,
                            opcode: site.opcode,
                            depth: site.depth,
                        }),
                    }
                }
                error => error,
            };
            if matches!(
                error,
                InterpreterError::ExecutionLimit
                    | InterpreterError::InvalidJniCall(_)
                    | InterpreterError::NativeLibrary { .. }
                    | InterpreterError::UnsupportedMethod { native: true, .. }
            ) || site.in_initializer
                || (!state.composing
                    && (site.depth == 0
                        || matches!(error, InterpreterError::InvalidCallArgument(_))))
            {
                return Err(error);
            }
            let operation = match &error {
                InterpreterError::UnsupportedMethod {
                    class_name,
                    method_name,
                    ..
                } => format!("{class_name}->{method_name}"),
                InterpreterError::ApplicationUnavailable(field) => field.clone(),
                InterpreterError::NativeLibrary { operation, .. }
                | InterpreterError::InvalidCallArgument(operation) => operation.clone(),
                _ => method.clone(),
            };
            state.next_activity_class = None;
            BasicView::diagnostic_with_operation(
                "Activity 兼容性提示",
                format!(
                    "{method} at pc {} (0x{:02x}, depth {}): {error}",
                    site.pc, site.opcode, site.depth
                ),
                Some(operation),
            )
        }
        Ok(_) if state.widgets.root.is_some() => state.widgets.snapshot()?,
        Ok(_) if state.interactions.active() => state
            .root_view
            .clone()
            .ok_or(InterpreterError::ViewMissing)?,
        Ok(_) => state.root_view.take().unwrap_or_else(|| {
            BasicView::diagnostic(
                "Activity 已启动",
                format!("{activity_class_name} 没有生成可显示的界面。"),
            )
        }),
    };
    Ok(ActivityExecution {
        root_view,
        executed_instructions: state.spent,
        next_activity_class: state.next_activity_class.take(),
    })
}

// One launch owns the heap across Application startup and Activity redirects.
// Registers and captured fields copy handles, including for cyclic objects.
#[derive(Default)]
struct InstanceData {
    array_slots: usize,
    fields: BTreeMap<u32, RegisterValue>,
    locale: Option<String>,
    items: Vec<RegisterValue>,
    callback: Option<(RegisterValue, String)>,
}

#[derive(Default, Clone, Copy)]
struct Site {
    index: u32,
    at_entry: bool,
    in_initializer: bool,
    pc: usize,
    opcode: u8,
    depth: u8,
}

impl Site {
    fn entry(method: &DexMethod) -> Self {
        Self {
            index: method.method_index,
            at_entry: true,
            ..Self::default()
        }
    }
}

#[derive(Default)]
struct Execution {
    app: application::AppState,
    native_source: Option<Box<crate::NativeProbe>>,
    native_methods: Option<crate::native::Bindings>,
    jni_calls: u32,
    spent: u32,
    array_slots: usize,
    site: Site,
    objects: Vec<InstanceData>,
    interned: BTreeMap<u32, Arc<str>>,
    reusable: Vec<usize>,
    pinned_array_slots: usize,
    root_view: Option<BasicView>,
    widgets: widgets::Widgets,
    interactions: composition::interaction::Interactions,
    dispatching: bool,
    next_activity_class: Option<String>,
    composing: bool,
    attached: Option<usize>,
    activity: Option<RegisterValue>,
    tree: crate::compose::Composition,
    restart: Option<composition::RestartBinding>,
    pending_slot: Option<u32>,
    initialized: BTreeSet<String>,
    statics: BTreeMap<u32, RegisterValue>,
}
impl Execution {
    fn literal(&mut self, dex: &DexFile, index: u32) -> Result<RegisterValue, InterpreterError> {
        let value = dex
            .string_at(index)
            .ok_or(InterpreterError::InvalidConstant)?;
        Ok(RegisterValue::String(
            self.interned
                .entry(index)
                .or_insert_with(|| Arc::from(value))
                .clone(),
        ))
    }

    fn allocate(&mut self, descriptor: &str) -> RegisterValue {
        let id = self.reusable.pop().unwrap_or_else(|| {
            let id = self.objects.len();
            self.objects.push(InstanceData::default());
            id
        });
        RegisterValue::Instance {
            class_name: descriptor.into(),
            id,
        }
    }
}

const MAX_DEPTH: u8 = 8;
const MAX_STARTUP_FRAMES: u8 = 12;

fn method_frame<'a>(
    dex: &DexFile,
    method: &'a DexMethod,
    parameter_values: &[RegisterValue],
) -> Result<(&'a DexCode, Vec<RegisterValue>), InterpreterError> {
    let code = method
        .code
        .as_ref()
        .ok_or(InterpreterError::InvalidMethodReference)?;
    if code.ins_size > code.registers_size || parameter_values.len() != usize::from(code.ins_size) {
        return Err(InterpreterError::InvalidRegister);
    }
    let mut registers = vec![RegisterValue::Object; usize::from(code.registers_size)];
    registers[usize::from(code.registers_size - code.ins_size)..]
        .clone_from_slice(parameter_values);
    let signature = dex
        .method_reference(method.method_index)
        .ok_or(InterpreterError::InvalidMethodReference)?;
    let mut slot = usize::from(code.registers_size - code.ins_size)
        + usize::from(method.access_flags & 8 == 0);
    for ty in &signature.parameter_types {
        if ty.starts_with(['[', 'L']) && matches!(registers.get(slot), Some(RegisterValue::Int(0)))
        {
            registers[slot] = RegisterValue::Null;
        }
        slot += if matches!(ty.as_str(), "J" | "D") {
            2
        } else {
            1
        };
    }
    Ok((code, registers))
}

fn execute_method<'a>(
    dex: &'a DexFile,
    mut method: &'a DexMethod,
    call_depth: u8,
    parameter_values: &[RegisterValue],
    resources: Option<&RuntimeResources>,
    state: &mut Execution,
) -> Result<Option<RegisterValue>, InterpreterError> {
    if state.app.starting {
        state.site = Site::entry(method);
    }
    if call_depth > MAX_DEPTH || state.app.suspended_frames + call_depth >= MAX_STARTUP_FRAMES {
        return Err(InterpreterError::ExecutionLimit);
    }
    let (mut code, mut registers) = method_frame(dex, method, parameter_values)?;
    let declared_result = result_opcode(
        &dex.method_reference(method.method_index)
            .ok_or(InterpreterError::InvalidMethodReference)?
            .return_type,
    );
    let mut pending_result = None;
    let mut expected_move = None;
    let mut program_counter = 0usize;
    while program_counter < code.instructions.len() {
        let instruction = code.instructions[program_counter];
        let opcode = instruction as u8;
        state.site = Site {
            index: method.method_index,
            at_entry: false,
            in_initializer: state.app.suspended_frames > 0,
            pc: program_counter,
            opcode,
            depth: call_depth + state.app.suspended_frames,
        };
        if state.spent >= MAX_EXECUTION_INSTRUCTIONS || state.objects.len() > MAX_HEAP_OBJECTS {
            return Err(InterpreterError::ExecutionLimit);
        }
        state.spent += 1;
        if !matches!(opcode, OP_MOVE_RESULT..=OP_MOVE_RESULT_OBJECT) {
            pending_result = None;
        }
        match opcode {
            OP_NOP => {
                program_counter += 1;
            }
            OP_MOVE | 0x04 | OP_MOVE_OBJECT => {
                let destination = usize::from(((instruction >> 8) & 0x0f) as u8);
                let source = usize::from((instruction >> 12) as u8);
                copy_register(
                    &mut registers,
                    destination,
                    source,
                    (0x04..=0x06).contains(&opcode),
                )?;
                program_counter += 1;
            }
            OP_MOVE_FROM16 | 0x05 | OP_MOVE_OBJECT_FROM16 => {
                let destination = usize::from((instruction >> 8) as u8);
                let source = usize::from(
                    *code
                        .instructions
                        .get(program_counter + 1)
                        .ok_or(InterpreterError::InvalidInstruction)?,
                );
                copy_register(
                    &mut registers,
                    destination,
                    source,
                    (0x04..=0x06).contains(&opcode),
                )?;
                program_counter += 2;
            }
            OP_MOVE_16 | 0x06 | OP_MOVE_OBJECT_16 => {
                let destination = usize::from(
                    *code
                        .instructions
                        .get(program_counter + 1)
                        .ok_or(InterpreterError::InvalidInstruction)?,
                );
                let source = usize::from(
                    *code
                        .instructions
                        .get(program_counter + 2)
                        .ok_or(InterpreterError::InvalidInstruction)?,
                );
                copy_register(
                    &mut registers,
                    destination,
                    source,
                    (0x04..=0x06).contains(&opcode),
                )?;
                program_counter += 3;
            }
            OP_RETURN_VOID if declared_result.is_none() => return Ok(None),
            OP_RETURN_VOID => return Err(InterpreterError::InvalidOperand),
            OP_RETURN | OP_RETURN_OBJECT | OP_RETURN_WIDE => {
                if declared_result != Some(opcode - (OP_RETURN - OP_MOVE_RESULT)) {
                    return Err(InterpreterError::InvalidOperand);
                }
                let source = usize::from(instruction >> 8);
                let raw = raw_register(&registers, source)?;
                use RegisterValue::{Int, Null, Object, Wide, WideHigh, Zero};
                let value = match (opcode, raw) {
                    (OP_RETURN, Zero) => Int(0),
                    (OP_RETURN, word @ Int(_)) => word,
                    (OP_RETURN_WIDE, wide @ Wide(_)) => {
                        check_pair(&registers, source)?;
                        wide
                    }
                    (OP_RETURN_OBJECT, Zero) => Null,
                    (OP_RETURN_OBJECT, Object) if state.dispatching => {
                        return Err(InterpreterError::InvalidOperand);
                    }
                    (OP_RETURN_OBJECT, object)
                        if !matches!(object, Int(_) | Wide(_) | WideHigh) =>
                    {
                        object
                    }
                    _ => {
                        return Err(InterpreterError::InvalidCallArgument(format!(
                            "{}->{}",
                            method.declaring_class, method.name
                        )));
                    }
                };
                return Ok(Some(value));
            }
            OP_MOVE_RESULT | OP_MOVE_RESULT_OBJECT | OP_MOVE_RESULT_WIDE => {
                let destination = usize::from(instruction >> 8);
                if expected_move.take() != Some(opcode) {
                    return Err(InterpreterError::InvalidOperand);
                }
                let value = pending_result
                    .take()
                    .ok_or(InterpreterError::InvalidInstruction)?;
                if opcode == OP_MOVE_RESULT_WIDE {
                    let RegisterValue::Wide(value) = value else {
                        return Err(InterpreterError::InvalidOperand);
                    };
                    set_wide(&mut registers, destination, value)?;
                } else {
                    if matches!(value, RegisterValue::Wide(_) | RegisterValue::WideHigh) {
                        return Err(InterpreterError::InvalidOperand);
                    }
                    let value = typed_zero(value, opcode == OP_MOVE_RESULT_OBJECT);
                    set_register(&mut registers, destination, value)?;
                }
                program_counter += 1;
            }
            0x16..=0x19 => {
                let destination = usize::from(instruction >> 8);
                let words = match opcode {
                    0x17 => 2,
                    0x18 => 4,
                    _ => 1,
                };
                let mut value = 0i64;
                for &word in code
                    .instructions
                    .get(program_counter + 1..=program_counter + words)
                    .ok_or(InterpreterError::InvalidInstruction)?
                    .iter()
                    .rev()
                {
                    value = (value << 16) | i64::from(word);
                }
                let wide = match opcode {
                    0x16 => i64::from(value as i16),
                    0x17 => i64::from(value as i32),
                    0x19 => value << 48,
                    _ => value,
                };
                set_wide(&mut registers, destination, wide)?;
                program_counter += 1 + words;
            }
            OP_MOVE_EXCEPTION => {
                let destination = usize::from((instruction >> 8) as u8);
                set_register(&mut registers, destination, RegisterValue::Object)?;
                program_counter += 1;
            }
            OP_CONST_4 => {
                let destination = usize::from(((instruction >> 8) & 0x0f) as u8);
                let literal = ((instruction >> 12) & 0x0f) as i8;
                let literal = if literal & 0x08 != 0 {
                    literal | !0x0f
                } else {
                    literal
                };
                set_register(
                    &mut registers,
                    destination,
                    literal_word(i32::from(literal)),
                )?;
                program_counter += 1;
            }
            OP_CONST_16 => {
                let destination = usize::from((instruction >> 8) as u8);
                let literal = i32::from(i16::from_le_bytes(
                    code.instructions
                        .get(program_counter + 1)
                        .ok_or(InterpreterError::InvalidInstruction)?
                        .to_le_bytes(),
                ));
                set_register(&mut registers, destination, literal_word(literal))?;
                program_counter += 2;
            }
            OP_CONST => {
                let destination = usize::from((instruction >> 8) as u8);
                let low = *code
                    .instructions
                    .get(program_counter + 1)
                    .ok_or(InterpreterError::InvalidInstruction)?;
                let high = *code
                    .instructions
                    .get(program_counter + 2)
                    .ok_or(InterpreterError::InvalidInstruction)?;
                let literal = i32::from_le_bytes([
                    low as u8,
                    (low >> 8) as u8,
                    high as u8,
                    (high >> 8) as u8,
                ]);
                set_register(&mut registers, destination, literal_word(literal))?;
                program_counter += 3;
            }
            OP_CONST_HIGH16 => {
                let destination = usize::from((instruction >> 8) as u8);
                let literal = i32::from(i16::from_le_bytes(
                    code.instructions
                        .get(program_counter + 1)
                        .ok_or(InterpreterError::InvalidInstruction)?
                        .to_le_bytes(),
                )) << 16;
                set_register(&mut registers, destination, literal_word(literal))?;
                program_counter += 2;
            }
            OP_CONST_STRING => {
                let destination = usize::from((instruction >> 8) as u8);
                let string_index = *code
                    .instructions
                    .get(program_counter + 1)
                    .ok_or(InterpreterError::InvalidInstruction)?;
                set_register(
                    &mut registers,
                    destination,
                    state.literal(dex, u32::from(string_index))?,
                )?;
                program_counter += 2;
            }
            OP_CONST_STRING_JUMBO => {
                let destination = usize::from((instruction >> 8) as u8);
                let low = *code
                    .instructions
                    .get(program_counter + 1)
                    .ok_or(InterpreterError::InvalidInstruction)?;
                let high = *code
                    .instructions
                    .get(program_counter + 2)
                    .ok_or(InterpreterError::InvalidInstruction)?;
                let string_index = u32::from(low) | (u32::from(high) << 16);
                set_register(
                    &mut registers,
                    destination,
                    state.literal(dex, string_index)?,
                )?;
                program_counter += 3;
            }
            OP_CONST_CLASS => {
                let destination = usize::from((instruction >> 8) as u8);
                let type_index = u32::from(
                    *code
                        .instructions
                        .get(program_counter + 1)
                        .ok_or(InterpreterError::InvalidInstruction)?,
                );
                let type_descriptor = dex
                    .type_descriptor_at(type_index)
                    .ok_or(InterpreterError::InvalidConstant)?
                    .to_string();
                set_register(
                    &mut registers,
                    destination,
                    RegisterValue::Class(type_descriptor),
                )?;
                program_counter += 2;
            }
            OP_NEW_INSTANCE => {
                let destination = usize::from((instruction >> 8) as u8);
                let type_index = u32::from(
                    *code
                        .instructions
                        .get(program_counter + 1)
                        .ok_or(InterpreterError::InvalidInstruction)?,
                );
                let type_descriptor = dex
                    .type_descriptor_at(type_index)
                    .ok_or(InterpreterError::InvalidConstant)?;
                if state.app.application.is_some() {
                    application::initialize_class(
                        dex,
                        type_descriptor,
                        resources,
                        state,
                        call_depth + 1,
                    )?;
                }
                let value = state.new_instance(type_descriptor);
                set_register(&mut registers, destination, value)?;
                program_counter += 2;
            }
            OP_CHECK_CAST => {
                let register = usize::from((instruction >> 8) as u8);
                let type_index = u32::from(
                    *code
                        .instructions
                        .get(program_counter + 1)
                        .ok_or(InterpreterError::InvalidInstruction)?,
                );
                let target = dex
                    .type_descriptor_at(type_index)
                    .ok_or(InterpreterError::InvalidConstant)?;
                let value = get_register(&registers, register)?;
                if state.dispatching
                    && !matches!(value, RegisterValue::Int(0) | RegisterValue::Null)
                    && !reference_matches(&value, dex, target)
                {
                    return Err(InterpreterError::InvalidOperand);
                }
                program_counter += 2;
            }
            OP_INSTANCE_OF | 0x23 => {
                let a = usize::from((instruction >> 8) & 15);
                let b = usize::from(instruction >> 12);
                let source = get_register(&registers, b)?;
                let ty = dex
                    .type_descriptor_at(u32::from(
                        *code
                            .instructions
                            .get(program_counter + 1)
                            .ok_or(InterpreterError::InvalidInstruction)?,
                    ))
                    .ok_or(InterpreterError::InvalidConstant)?;
                let value = if opcode == OP_INSTANCE_OF {
                    let matches = reference_matches(&source, dex, ty);
                    RegisterValue::Int(i32::from(matches))
                } else {
                    let RegisterValue::Int(size) = source else {
                        return Err(InterpreterError::InvalidOperand);
                    };
                    let size =
                        usize::try_from(size).map_err(|_| InterpreterError::InvalidOperand)?;
                    let element = ty
                        .strip_prefix('[')
                        .ok_or(InterpreterError::InvalidOperand)?;
                    if size > 65536 - state.array_slots {
                        return Err(InterpreterError::ExecutionLimit);
                    }
                    state.array_slots += size;
                    let array = state.allocate(ty);
                    if let RegisterValue::Instance { id, .. } = array {
                        state.objects[id].array_slots = size;
                        state.objects[id]
                            .items
                            .resize(size, default_field_value(element));
                    }
                    array
                };
                set_register(&mut registers, a, value)?;
                program_counter += 2;
            }
            0x24 | 0x25 => {
                // filled-new-array uses the same 35c/3rc register encoding as invoke.
                let (ty, sources) = if opcode == 0x24 {
                    decode_invoke(instruction, code, program_counter)?
                } else {
                    decode_invoke_range(instruction, code, program_counter)?
                };
                let descriptor = dex
                    .type_descriptor_at(ty)
                    .ok_or(InterpreterError::InvalidConstant)?;
                let element = descriptor
                    .strip_prefix('[')
                    .ok_or(InterpreterError::InvalidOperand)?;
                if !matches!(element, "I" | "B" | "Z" | "F" | "S" | "C")
                    && !element.starts_with(['[', 'L'])
                {
                    return Err(InterpreterError::InvalidOperand);
                }
                if sources.len() > 65536 - state.array_slots {
                    return Err(InterpreterError::ExecutionLimit);
                }
                let items = sources
                    .iter()
                    .map(|r| get_register(&registers, usize::from(*r)))
                    .collect::<Result<Vec<_>, _>>()?;
                state.array_slots += items.len();
                let array = state.allocate(descriptor);
                if let RegisterValue::Instance { id, .. } = array {
                    state.objects[id].array_slots = items.len();
                    state.objects[id].items = items;
                }
                pending_result = Some(array);
                expected_move = Some(OP_MOVE_RESULT_OBJECT);
                program_counter += 3;
            }
            OP_ARRAY_LENGTH => {
                let RegisterValue::Instance { id, class_name } =
                    get_register(&registers, usize::from(instruction >> 12))?
                else {
                    return Err(InterpreterError::InvalidOperand);
                };
                if !class_name.starts_with('[') {
                    return Err(InterpreterError::InvalidOperand);
                }
                set_register(
                    &mut registers,
                    usize::from((instruction >> 8) & 15),
                    RegisterValue::Int(state.objects[id].items.len() as i32),
                )?;
                program_counter += 1;
            }
            OP_MONITOR_ENTER | OP_MONITOR_EXIT => {
                program_counter += 1;
            }
            OP_IGET_START..=OP_IPUT_END => {
                let field_index = u32::from(
                    *code
                        .instructions
                        .get(program_counter + 1)
                        .ok_or(InterpreterError::InvalidInstruction)?,
                );
                let (field_index, field) = dex
                    .resolve_field(field_index)
                    .ok_or(InterpreterError::InvalidMethodReference)?;
                let a = usize::from((instruction >> 8) & 15);
                let b = usize::from(instruction >> 12);
                let receiver = get_register(&registers, b)?;
                if field.access_flags.is_some_and(|flags| flags & 8 != 0)
                    || ((state.app.starting || state.dispatching) && field.access_flags.is_none())
                    // Activity-only probes can still carry untyped platform
                    // placeholders. A full launch has a real Application heap.
                    || (state.app.application.is_some() && field.access_flags.is_some()
                        && matches!(&receiver, RegisterValue::Instance {class_name,..}
                            if !dex.is_subtype(class_name, &field.declaring_class)))
                {
                    return Err(InterpreterError::InvalidOperand);
                }
                if opcode <= OP_IGET_END {
                    let value = match receiver {
                        RegisterValue::Instance { id, .. } => state.objects[id]
                            .fields
                            .get(&field_index)
                            .cloned()
                            .unwrap_or_else(|| default_field_value(&field.field_type)),
                        _ if state.composing || state.app.starting || state.dispatching => {
                            return Err(InterpreterError::InvalidOperand);
                        }
                        _ => default_field_value(&field.field_type),
                    };
                    if let RegisterValue::Wide(n) = value {
                        set_wide(&mut registers, a, n)?;
                    } else {
                        set_register(
                            &mut registers,
                            a,
                            typed_zero(value, field.field_type.starts_with(['L', '['])),
                        )?;
                    }
                } else if let RegisterValue::Instance { id, .. } = receiver {
                    state.objects[id]
                        .fields
                        .insert(field_index, get_register(&registers, a)?);
                } else if state.composing || state.app.starting || state.dispatching {
                    return Err(InterpreterError::InvalidOperand);
                }
                program_counter += 2;
            }
            OP_AGET_START..=OP_APUT_END => {
                let a = usize::from(instruction >> 8);
                let bc = *code
                    .instructions
                    .get(program_counter + 1)
                    .ok_or(InterpreterError::InvalidInstruction)?;
                let RegisterValue::Instance { id, class_name } =
                    get_register(&registers, usize::from(bc & 255))?
                else {
                    return Err(InterpreterError::InvalidOperand);
                };
                if !class_name.starts_with('[') {
                    return Err(InterpreterError::InvalidOperand);
                }
                let RegisterValue::Int(index) = get_register(&registers, usize::from(bc >> 8))?
                else {
                    return Err(InterpreterError::InvalidOperand);
                };
                let item = state.objects[id]
                    .items
                    .get_mut(index as usize)
                    .ok_or(InterpreterError::InvalidOperand)?;
                if opcode <= OP_AGET_END {
                    if let RegisterValue::Wide(n) = item {
                        set_wide(&mut registers, a, *n)?;
                    } else {
                        set_register(&mut registers, a, typed_zero(item.clone(), opcode == 0x46))?;
                    }
                } else {
                    *item = get_register(&registers, a)?;
                }
                program_counter += 2;
            }
            0x90..=0x9a | 0xb0..=0xba | 0xd0..=0xe2 => {
                program_counter +=
                    numeric::integer_op(&mut registers, &code.instructions[program_counter..])?;
            }
            OP_SGET..=OP_SPUT_END => {
                let reg = usize::from(instruction >> 8);
                let idx = u32::from(
                    *code
                        .instructions
                        .get(program_counter + 1)
                        .ok_or(InterpreterError::InvalidInstruction)?,
                );
                let (idx, field) = dex
                    .resolve_field(idx)
                    .ok_or(InterpreterError::InvalidConstant)?;
                if field.access_flags.is_some_and(|flags| flags & 8 == 0) {
                    return Err(InterpreterError::InvalidOperand);
                }
                let owner = field.declaring_class.as_str();
                if state.app.application.is_some() {
                    application::initialize_class(dex, owner, resources, state, call_depth + 1)?;
                }
                if opcode >= OP_SPUT_START {
                    if (state.app.starting || state.dispatching) && field.access_flags.is_none() {
                        return Err(InterpreterError::InvalidConstant);
                    }
                    state.statics.insert(idx, get_register(&registers, reg)?);
                } else {
                    // Isolated Activity probes only initialize generated Compose singletons.
                    if state.app.application.is_none()
                        && owner
                            .rsplit('/')
                            .next()
                            .is_some_and(|n| n.starts_with("ComposableSingletons$"))
                        && state.initialized.insert(owner.to_owned())
                        && let Some(init) = dex
                            .find_class(owner)
                            .and_then(|c| c.find_method("<clinit>"))
                    {
                        let site = state.site;
                        execute_method(dex, init, call_depth + 1, &[], resources, state)?;
                        state.site = site;
                    }
                    let value = if let Some(value) = state.statics.get(&idx) {
                        value.clone()
                    } else if let Some(value) = field.initial_value {
                        static_field_value(state, dex, value)?
                    } else if field.access_flags.is_some() && state.initialized.contains(owner) {
                        default_field_value(&field.field_type)
                    } else if opcode == OP_SGET_OBJECT
                        && !state.app.starting
                        && (owner.starts_with("Landroidx/compose/") || owner == "Lkotlin/Unit;")
                    {
                        let instance = state.allocate(&field.field_type);
                        state.statics.insert(idx, instance.clone());
                        instance
                    } else if owner == "Landroid/os/Build$VERSION;"
                        && field.name == "SDK_INT"
                        && field.field_type == "I"
                    {
                        RegisterValue::Int(24)
                    } else if owner == "Ljava/lang/Boolean;"
                        && field.name == "TYPE"
                        && field.field_type == "Ljava/lang/Class;"
                    {
                        RegisterValue::Class("Z".to_string())
                    } else if owner == "Ljava/lang/Boolean;"
                        && matches!(field.name.as_str(), "TRUE" | "FALSE")
                    {
                        RegisterValue::BoxedBoolean(field.name == "TRUE")
                    } else if state.app.starting || state.dispatching {
                        return Err(InterpreterError::InvalidConstant);
                    } else if opcode == OP_SGET_OBJECT
                        && state.composing
                        && dex.is_subtype(&field.field_type, "Landroid/app/Application;")
                    {
                        return Err(InterpreterError::ApplicationUnavailable(format!(
                            "{}->{}",
                            owner, field.name
                        )));
                    } else if opcode == OP_SGET_OBJECT {
                        RegisterValue::Object
                    } else {
                        default_field_value(&field.field_type)
                    };
                    if let RegisterValue::Wide(n) = value {
                        set_wide(&mut registers, reg, n)?;
                    } else {
                        set_register(
                            &mut registers,
                            reg,
                            typed_zero(value, field.field_type.starts_with(['L', '['])),
                        )?;
                    }
                }
                program_counter += 2;
            }
            OP_GOTO | OP_GOTO_16 | OP_GOTO_32 => {
                let offset = match opcode {
                    OP_GOTO => i32::from((instruction >> 8) as i8),
                    OP_GOTO_16 => i32::from(i16::from_le_bytes(
                        code.instructions
                            .get(program_counter + 1)
                            .ok_or(InterpreterError::InvalidInstruction)?
                            .to_le_bytes(),
                    )),
                    _ => {
                        let low = *code
                            .instructions
                            .get(program_counter + 1)
                            .ok_or(InterpreterError::InvalidInstruction)?;
                        let high = *code
                            .instructions
                            .get(program_counter + 2)
                            .ok_or(InterpreterError::InvalidInstruction)?;
                        i32::from_le_bytes([
                            low as u8,
                            (low >> 8) as u8,
                            high as u8,
                            (high >> 8) as u8,
                        ])
                    }
                };
                program_counter = branch_target(program_counter, offset, code.instructions.len())?;
            }
            0x2d..=0x31 | 0x7b..=0x8f | 0x9b..=0xaf | 0xbb..=0xcf => {
                program_counter +=
                    numeric::apply(&mut registers, &code.instructions[program_counter..])?;
            }
            OP_IF_EQ | OP_IF_NE | OP_IF_LT | OP_IF_GE | OP_IF_GT | OP_IF_LE => {
                let left_register = usize::from(((instruction >> 8) & 0x0f) as u8);
                let right_register = usize::from((instruction >> 12) as u8);
                let left = get_register(&registers, left_register)?;
                let right = get_register(&registers, right_register)?;
                if (state.composing || state.app.starting || state.dispatching)
                    && (matches!(left, RegisterValue::Object)
                        || matches!(right, RegisterValue::Object))
                {
                    return Err(InterpreterError::InvalidOperand);
                }
                let should_branch = match (left, right) {
                    (RegisterValue::Null, RegisterValue::Int(0))
                    | (RegisterValue::Int(0), RegisterValue::Null) => opcode == OP_IF_EQ,
                    (RegisterValue::Int(left), RegisterValue::Int(right)) => match opcode {
                        OP_IF_EQ => left == right,
                        OP_IF_NE => left != right,
                        OP_IF_LT => left < right,
                        OP_IF_GE => left >= right,
                        OP_IF_GT => left > right,
                        OP_IF_LE => left <= right,
                        _ => false,
                    },
                    (RegisterValue::String(left), RegisterValue::String(right)) => match opcode {
                        OP_IF_EQ => Arc::ptr_eq(&left, &right),
                        OP_IF_NE => !Arc::ptr_eq(&left, &right),
                        _ => return Err(InterpreterError::InvalidOperand),
                    },
                    (left, right) => match opcode {
                        OP_IF_EQ => left == right,
                        OP_IF_NE => left != right,
                        _ => false,
                    },
                };
                let offset = i16::from_le_bytes(
                    code.instructions
                        .get(program_counter + 1)
                        .ok_or(InterpreterError::InvalidInstruction)?
                        .to_le_bytes(),
                );
                if should_branch {
                    program_counter =
                        branch_target(program_counter, i32::from(offset), code.instructions.len())?;
                } else {
                    program_counter += 2;
                }
            }
            OP_IF_EQZ | OP_IF_NEZ | OP_IF_LTZ | OP_IF_GEZ | OP_IF_GTZ | OP_IF_LEZ => {
                let register = usize::from((instruction >> 8) as u8);
                let value = get_register(&registers, register)?;
                let value = match value {
                    RegisterValue::Int(value) => value,
                    RegisterValue::Null if matches!(opcode, OP_IF_EQZ | OP_IF_NEZ) => 0,
                    RegisterValue::Object
                        if state.composing || state.app.starting || state.dispatching =>
                    {
                        return Err(InterpreterError::InvalidOperand);
                    }
                    _ if matches!(opcode, OP_IF_EQZ | OP_IF_NEZ) => 1,
                    _ => return Err(InterpreterError::InvalidOperand),
                };
                let should_branch = match opcode {
                    OP_IF_EQZ => value == 0,
                    OP_IF_NEZ => value != 0,
                    OP_IF_LTZ => value < 0,
                    OP_IF_GEZ => value >= 0,
                    OP_IF_GTZ => value > 0,
                    OP_IF_LEZ => value <= 0,
                    _ => false,
                };
                let offset = i16::from_le_bytes(
                    code.instructions
                        .get(program_counter + 1)
                        .ok_or(InterpreterError::InvalidInstruction)?
                        .to_le_bytes(),
                );
                if should_branch {
                    program_counter =
                        branch_target(program_counter, i32::from(offset), code.instructions.len())?;
                } else {
                    program_counter += 2;
                }
            }
            OP_PACKED_SWITCH | OP_SPARSE_SWITCH => {
                let register = usize::from((instruction >> 8) as u8);
                let value = match get_register(&registers, register)? {
                    RegisterValue::Int(value) => value,
                    _ => return Err(InterpreterError::InvalidOperand),
                };
                let payload_offset = read_i32_instruction(&code.instructions, program_counter + 1)?;
                let payload =
                    branch_target(program_counter, payload_offset, code.instructions.len())?;
                let payload_kind = *code
                    .instructions
                    .get(payload)
                    .ok_or(InterpreterError::InvalidInstruction)?;
                let size = usize::from(
                    *code
                        .instructions
                        .get(payload + 1)
                        .ok_or(InterpreterError::InvalidInstruction)?,
                );
                let target_offset = if opcode == OP_PACKED_SWITCH {
                    if payload_kind != 0x0100 {
                        return Err(InterpreterError::InvalidInstruction);
                    }
                    let first_key = read_i32_instruction(&code.instructions, payload + 2)?;
                    let index = value.checked_sub(first_key).and_then(|index| {
                        usize::try_from(index).ok().filter(|index| *index < size)
                    });
                    index
                        .map(|index| {
                            read_i32_instruction(&code.instructions, payload + 4 + index * 2)
                        })
                        .transpose()?
                } else {
                    if payload_kind != 0x0200 {
                        return Err(InterpreterError::InvalidInstruction);
                    }
                    let mut target_offset = None;
                    for index in 0..size {
                        let key =
                            read_i32_instruction(&code.instructions, payload + 2 + index * 2)?;
                        if key == value {
                            target_offset = Some(read_i32_instruction(
                                &code.instructions,
                                payload + 2 + size * 2 + index * 2,
                            )?);
                            break;
                        }
                    }
                    target_offset
                };
                program_counter = target_offset
                    .map(|offset| branch_target(program_counter, offset, code.instructions.len()))
                    .transpose()?
                    .unwrap_or(program_counter + 3);
            }
            OP_INVOKE_DIRECT
            | OP_INVOKE_SUPER
            | OP_INVOKE_STATIC
            | OP_INVOKE_VIRTUAL
            | OP_INVOKE_INTERFACE
            | OP_INVOKE_VIRTUAL_RANGE
            | OP_INVOKE_SUPER_RANGE
            | OP_INVOKE_DIRECT_RANGE
            | OP_INVOKE_STATIC_RANGE
            | OP_INVOKE_INTERFACE_RANGE => {
                let (method_index, argument_registers) = if matches!(
                    opcode,
                    OP_INVOKE_VIRTUAL_RANGE
                        | OP_INVOKE_SUPER_RANGE
                        | OP_INVOKE_DIRECT_RANGE
                        | OP_INVOKE_STATIC_RANGE
                        | OP_INVOKE_INTERFACE_RANGE
                ) {
                    decode_invoke_range(instruction, code, program_counter)?
                } else {
                    decode_invoke(instruction, code, program_counter)?
                };
                let method_reference = dex
                    .method_reference(method_index)
                    .ok_or(InterpreterError::InvalidMethodReference)?;
                let mut arguments = argument_registers
                    .iter()
                    .map(|register| raw_register(&registers, usize::from(*register)))
                    .collect::<Result<Vec<_>, _>>()?;
                // 35c/3rc count words. The high word must follow its low
                // register in the original frame, not just in the argument copy.
                let mut word =
                    usize::from(!matches!(opcode, OP_INVOKE_STATIC | OP_INVOKE_STATIC_RANGE));
                if word == 1
                    && matches!(
                        arguments.first(),
                        Some(RegisterValue::Null | RegisterValue::Zero)
                    )
                {
                    arguments[0] = RegisterValue::Int(0);
                }
                for descriptor in &method_reference.parameter_types {
                    let arg = arguments
                        .get_mut(word)
                        .ok_or(InterpreterError::InvalidOperand)?;
                    let reference_type = descriptor.starts_with(['L', '[']);
                    // A typed null or a computed zero must keep its type even
                    // through ordinary DEX helpers on the way to a native call.
                    if matches!(
                        (&*arg, reference_type),
                        (RegisterValue::Null, false) | (RegisterValue::Int(0), true)
                    ) {
                        let owner = &method_reference.declaring_class;
                        let operation = format!("{owner}->{}", method_reference.name);
                        if matches!(opcode, OP_INVOKE_STATIC | OP_INVOKE_STATIC_RANGE)
                            && lookup_method(dex, owner, method_reference, true)
                                .is_some_and(|m| m.access_flags & 0x100 != 0)
                        {
                            return Err(InterpreterError::InvalidJniCall(operation));
                        }
                        return Err(InterpreterError::InvalidCallArgument(operation));
                    }
                    if matches!(arg, RegisterValue::Zero | RegisterValue::Null) {
                        *arg = RegisterValue::Int(0);
                    }
                    if matches!(descriptor.as_str(), "J" | "D") {
                        check_pair(&arguments, word)?;
                        if argument_registers[word].checked_add(1)
                            != Some(argument_registers[word + 1])
                        {
                            return Err(InterpreterError::InvalidOperand);
                        }
                        word += 2;
                    } else {
                        word += 1;
                    }
                }
                if word != arguments.len() {
                    return Err(InterpreterError::InvalidOperand);
                }
                if state.app.application.is_some()
                    && !matches!(opcode, OP_INVOKE_STATIC | OP_INVOKE_STATIC_RANGE)
                    && matches!(arguments.first(), Some(RegisterValue::Int(0)))
                {
                    return Err(InterpreterError::InvalidOperand);
                }
                // A constructor ending in super(...); return-void needs no
                // suspended caller. Replace the frame only for an actual parent
                // constructor on this same receiver, and count the return too.
                if method.name == "<init>"
                    && declared_result.is_none()
                    && matches!(opcode, OP_INVOKE_DIRECT | OP_INVOKE_DIRECT_RANGE)
                    && method_reference.name == "<init>"
                    && method_reference.return_type == "V"
                    && code.instructions.get(program_counter + 3) == Some(&0x000e)
                    && code.ins_size > 0
                    && argument_registers.first() == Some(&(code.registers_size - code.ins_size))
                    && dex
                        .find_class(&method.declaring_class)
                        .and_then(|c| c.superclass.as_ref())
                        == Some(&method_reference.declaring_class)
                    && let Some(parent) = find_method(
                        dex,
                        &method_reference.declaring_class,
                        method_reference,
                        false,
                    )
                {
                    if state.spent >= MAX_EXECUTION_INSTRUCTIONS {
                        return Err(InterpreterError::ExecutionLimit);
                    }
                    state.spent += 1;
                    method = parent;
                    if state.app.starting {
                        state.site = Site::entry(method);
                    }
                    (code, registers) = method_frame(dex, method, &arguments)?;
                    pending_result = None;
                    expected_move = None;
                    program_counter = 0;
                    continue;
                }
                expected_move = result_opcode(&method_reference.return_type);
                let site = state.site;
                pending_result = invoke_bridge(
                    opcode,
                    method_reference,
                    arguments,
                    BridgeContext {
                        dex,
                        call_depth,
                        resources,
                        argument_registers: &argument_registers,
                        registers: &mut registers,
                        state,
                    },
                )?;
                state.site = site;
                program_counter += 3;
            }
            _ => {
                return Err(InterpreterError::UnsupportedOpcode {
                    opcode,
                    program_counter,
                });
            }
        }
    }
    Err(InterpreterError::InvalidInstruction)
}

fn result_opcode(ty: &str) -> Option<u8> {
    match ty {
        "V" => None,
        "J" | "D" => Some(OP_MOVE_RESULT_WIDE),
        t if t.starts_with('L') || t.starts_with('[') => Some(OP_MOVE_RESULT_OBJECT),
        _ => Some(OP_MOVE_RESULT),
    }
}

fn check_pair(registers: &[RegisterValue], source: usize) -> Result<(), InterpreterError> {
    if !matches!(registers.get(source), Some(RegisterValue::Wide(_)))
        || registers.get(source + 1) != Some(&RegisterValue::WideHigh)
    {
        return Err(InterpreterError::InvalidOperand);
    }
    Ok(())
}

fn set_wide(
    registers: &mut [RegisterValue],
    destination: usize,
    value: i64,
) -> Result<(), InterpreterError> {
    set_register(registers, destination + 1, RegisterValue::WideHigh)?;
    set_register(registers, destination, RegisterValue::Wide(value))
}

fn decode_invoke(
    instruction: u16,
    code: &DexCode,
    program_counter: usize,
) -> Result<(u32, Vec<u16>), InterpreterError> {
    let register_specification = (instruction >> 8) as u8;
    let argument_count = usize::from(register_specification >> 4);
    let fifth_register = u16::from(register_specification & 0x0f);
    if argument_count > 5 {
        return Err(InterpreterError::InvalidInstruction);
    }
    let method_index = u32::from(
        *code
            .instructions
            .get(program_counter + 1)
            .ok_or(InterpreterError::InvalidInstruction)?,
    );
    let register_list = *code
        .instructions
        .get(program_counter + 2)
        .ok_or(InterpreterError::InvalidInstruction)?;
    let registers = [
        register_list & 0x000f,
        (register_list >> 4) & 0x000f,
        (register_list >> 8) & 0x000f,
        (register_list >> 12) & 0x000f,
        fifth_register,
    ];
    Ok((method_index, registers[..argument_count].to_vec()))
}

fn decode_invoke_range(
    instruction: u16,
    code: &DexCode,
    program_counter: usize,
) -> Result<(u32, Vec<u16>), InterpreterError> {
    let argument_count = usize::from((instruction >> 8) as u8);
    let method_index = u32::from(
        *code
            .instructions
            .get(program_counter + 1)
            .ok_or(InterpreterError::InvalidInstruction)?,
    );
    let first_register = *code
        .instructions
        .get(program_counter + 2)
        .ok_or(InterpreterError::InvalidInstruction)?;
    let registers = (0..argument_count)
        .map(|offset| {
            first_register
                .checked_add(
                    u16::try_from(offset).map_err(|_| InterpreterError::InvalidInstruction)?,
                )
                .ok_or(InterpreterError::InvalidRegister)
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok((method_index, registers))
}

struct BridgeContext<'a> {
    dex: &'a DexFile,
    call_depth: u8,
    resources: Option<&'a RuntimeResources>,
    argument_registers: &'a [u16],
    registers: &'a mut [RegisterValue],
    state: &'a mut Execution,
}

fn invoke_bridge(
    opcode: u8,
    reference: &DexMethodReference,
    arguments: Vec<RegisterValue>,
    bridge: BridgeContext<'_>,
) -> Result<Option<RegisterValue>, InterpreterError> {
    let BridgeContext {
        dex,
        call_depth,
        resources,
        argument_registers,
        registers,
        state,
    } = bridge;
    let class_name = reference.declaring_class.as_str();
    let method_name = reference.name.as_str();
    let return_type = reference.return_type.as_str();
    let is_static = matches!(opcode, OP_INVOKE_STATIC | OP_INVOKE_STATIC_RANGE);
    let dynamic = matches!(
        opcode,
        OP_INVOKE_VIRTUAL
            | OP_INVOKE_VIRTUAL_RANGE
            | OP_INVOKE_INTERFACE
            | OP_INVOKE_INTERFACE_RANGE
    );
    // Resolve guest overrides before a framework bridge can consume them.
    // A native override also hides a parent's executable implementation.
    if dynamic
        && state.app.application.is_some()
        && let Some(RegisterValue::Instance {
            class_name: receiver,
            ..
        }) = arguments.first()
        && let Some(target) = lookup_method(dex, receiver, reference, false)
    {
        if target.code.is_none() || target.access_flags & 0x500 != 0 {
            let actual = dex
                .method_reference(target.method_index)
                .ok_or(InterpreterError::InvalidMethodReference)?;
            return Err(unsupported_target(
                actual,
                opcode,
                target.access_flags & 0x100 != 0,
            ));
        }
        if state.app.starting || application::is_context_method(method_name) {
            return execute_method(dex, target, call_depth + 1, &arguments, resources, state);
        }
    }
    if let Some(result) = application::invoke(
        dex, resources, call_depth, state, reference, &arguments, opcode,
    ) {
        return result;
    }
    let static_target = if is_static && state.app.application.is_some() {
        let target = lookup_method(dex, class_name, reference, true);
        if let Some(method) = target
            && (method.declaring_class != class_name || method.access_flags & 0x100 != 0)
        {
            let caller = &dex
                .method_reference(state.site.index)
                .ok_or(InterpreterError::InvalidMethodReference)?
                .declaring_class;
            if !static_visible(dex, method, caller, class_name) {
                return Err(unsupported_target(
                    reference,
                    opcode,
                    method.access_flags & 0x100 != 0,
                ));
            }
        }
        let owner = target.map_or(class_name, |method| method.declaring_class.as_str());
        application::initialize_class(dex, owner, resources, state, call_depth + 1)?;
        target
    } else {
        None
    };
    if let Some(target) = static_target
        && target.access_flags & 0x100 != 0
    {
        let actual = dex
            .method_reference(target.method_index)
            .ok_or(InterpreterError::InvalidMethodReference)?;
        let unbound = || unsupported_target(actual, opcode, true);
        use crate::native::{Argument, ReturnValue};
        let function = state
            .native_methods
            .as_ref()
            .and_then(|bindings| bindings.function(target.method_index))
            .ok_or_else(unbound)?;
        let invalid = || {
            InterpreterError::InvalidJniCall(format!("{}->{}", actual.declaring_class, actual.name))
        };
        let mut args = [Argument::Int(0); 6];
        let args = args.get_mut(..arguments.len()).ok_or_else(unbound)?;
        for ((slot, reg), ty) in args
            .iter_mut()
            .zip(argument_registers)
            .zip(&actual.parameter_types)
        {
            let raw = registers
                .get(usize::from(*reg))
                .ok_or(InterpreterError::InvalidRegister)?;
            *slot = match (raw, ty.as_str()) {
                (RegisterValue::Zero | RegisterValue::Null, "Ljava/lang/String;") => Argument::Null,
                (RegisterValue::String(text), "Ljava/lang/String;") => Argument::Text(text),
                (RegisterValue::Zero, "I") => Argument::Int(0),
                (RegisterValue::Int(n), "I") => Argument::Int(*n),
                _ => return Err(invalid()),
            };
        }
        let (value, cost) = function.call(args).ok_or_else(invalid)?;
        state.spent += cost;
        if state.spent > MAX_EXECUTION_INSTRUCTIONS {
            return Err(InterpreterError::ExecutionLimit);
        }
        state.jni_calls += 1;
        return Ok(Some(match value {
            ReturnValue::Int(n) => RegisterValue::Int(n),
            ReturnValue::Text(text) => RegisterValue::String(text),
            ReturnValue::Null => RegisterValue::Null,
        }));
    }
    if is_static
        && class_name == "Ljava/lang/Integer;"
        && method_name == "toString"
        && reference.parameter_types == ["I"]
        && return_type == "Ljava/lang/String;"
        && let [RegisterValue::Int(n)] = arguments.as_slice()
    {
        return Ok(Some(RegisterValue::String(n.to_string().into())));
    }
    // On the initial Compose attachment the Activity is the decor view's
    // lifecycle / model / saved-state owner, if it implements that interface.
    if is_static
        && matches!(arguments.as_slice(), [RegisterValue::DecorView])
        && reference.parameter_types == ["Landroid/view/View;"]
        && state
            .objects
            .iter()
            .any(|instance| instance.callback.is_some())
        && let Some(
            activity @ RegisterValue::Instance {
                class_name: activity_class,
                ..
            },
        ) = state.activity.as_ref()
        && dex.is_subtype(activity_class, return_type)
        && dex
            .find_class(return_type)
            .is_some_and(|class| class.access_flags & 0x200 != 0)
        && let Some(lookup) =
            find_method(dex, class_name, reference, true).and_then(|m| m.code.as_ref())
        && composition::is_view_tree_lookup(dex, lookup, return_type)
    {
        return Ok(Some(activity.clone()));
    }
    if (dynamic && method_name == "setContent" && composition::compose_view(dex, class_name))
        || (is_static
            && class_name == "Landroidx/activity/compose/ComponentActivityKt;"
            && matches!(method_name, "setContent" | "setContent$default"))
    {
        composition::install(
            dex, resources, state, call_depth, reference, &arguments, is_static,
        )?;
        return Ok(None);
    }
    if is_static
        && class_name == "Ljava/lang/Boolean;"
        && method_name == "valueOf"
        && return_type == "Ljava/lang/Boolean;"
        && reference.parameter_types == ["Z"]
        && let [RegisterValue::Int(value)] = arguments.as_slice()
    {
        return Ok(Some(RegisterValue::BoxedBoolean(*value != 0)));
    }
    if dynamic
        && let [RegisterValue::BoxedBoolean(value)] = arguments.as_slice()
        && class_name == "Ljava/lang/Boolean;"
        && method_name == "booleanValue"
        && return_type == "Z"
    {
        return Ok(Some(RegisterValue::Int(i32::from(*value))));
    }
    if state.composing
        && dynamic
        && method_name == "getValue"
        && return_type == "Ljava/lang/Object;"
        && let [
            RegisterValue::Instance {
                class_name: receiver,
                id,
            },
        ] = arguments.as_slice()
        && let Some(value) = composition::initial_value(dex, state, receiver, *id, reference)
    {
        return Ok(Some(value));
    }
    if dynamic
        && matches!(arguments.first(), Some(RegisterValue::Composer))
        && !class_name.starts_with("Landroidx/compose/")
    {
        return composition::group_call(dex, state, reference, &arguments, opcode);
    }
    if class_name.starts_with("Landroidx/compose/") && method_name != "<init>" {
        return composition::invoke(
            dex, resources, state, call_depth, reference, &arguments, opcode,
        );
    }
    if let ("Ljava/lang/Integer;", "valueOf", [RegisterValue::Int(n)]) =
        (class_name, method_name, arguments.as_slice())
    {
        return Ok(Some(RegisterValue::BoxedInt(*n)));
    }
    if let (
        "Ljava/lang/Number;" | "Ljava/lang/Integer;",
        "intValue",
        [RegisterValue::BoxedInt(n)],
    ) = (class_name, method_name, arguments.as_slice())
    {
        return Ok(Some(RegisterValue::Int(*n)));
    }
    if class_name == "Lkotlin/jvm/internal/Intrinsics;"
        && is_static
        && matches!(
            method_name,
            "checkNotNullParameter" | "checkNotNullExpressionValue" | "checkNotNull"
        )
    {
        return if matches!(
            arguments.first(),
            None | Some(RegisterValue::Int(0) | RegisterValue::Object)
        ) {
            Err(InterpreterError::InvalidOperand)
        } else {
            Ok(None)
        };
    }
    if class_name == "Ljava/lang/Object;" && method_name == "<init>" {
        return Ok(None);
    }
    if is_static && class_name == VIEW_FACTORY_CLASS {
        return state.factory_view(method_name, &arguments).map(Some);
    }
    if (opcode == OP_INVOKE_DIRECT || opcode == OP_INVOKE_DIRECT_RANGE)
        && class_name == "Landroid/content/Intent;"
        && method_name == "<init>"
    {
        if arguments.is_empty() {
            return Ok(None);
        }
        let Some(receiver_register) = argument_registers.first() else {
            return Err(InterpreterError::InvalidViewArgument);
        };
        let target_class = arguments.iter().find_map(|argument| match argument {
            RegisterValue::Class(descriptor) => descriptor_to_class_name(descriptor),
            _ => None,
        });
        set_register(
            registers,
            usize::from(*receiver_register),
            RegisterValue::Intent { target_class },
        )?;
        return Ok(None);
    }
    if is_static
        && (class_name == "Ljava/lang/Float;"
            || (class_name == "Ljava/lang/Math;" && matches!(return_type, "D" | "F")))
        && let Some(value) = numeric::java(class_name, method_name, &arguments)
    {
        return Ok(Some(value));
    }
    if dynamic
        && !state.app.starting
        && matches!(
            method_name,
            "setOnClickListener"
                | "setText"
                | "setImageResource"
                | "addView"
                | "setOrientation"
                | "removeView"
                | "getChildAt"
                | "setEnabled"
                | "setClickable"
                | "setVisibility"
        )
        && let Some(RegisterValue::Instance { id, .. }) = arguments.first()
        && state.widgets.contains(*id)
    {
        return state
            .widgets
            .invoke(dex, resources, reference, &arguments, opcode);
    }
    if dynamic && !state.app.starting && !state.dispatching {
        match method_name {
            "getWindow" => {
                return Ok(Some(state.allocate("Landroid/view/Window;")));
            }
            "getDecorView" if class_name == "Landroid/view/Window;" => {
                return Ok(Some(RegisterValue::DecorView));
            }
            "findViewById" | "getChildAt" => {
                return Ok(Some(state.new_instance("Landroid/widget/LinearLayout;")));
            }
            "isAttachedToWindow" => return Ok(Some(RegisterValue::Int(1))),
            "getWidth" | "getHeight" => return Ok(Some(RegisterValue::Int(0))),
            "startActivity" => {
                if let Some(RegisterValue::Intent {
                    target_class: Some(target_class),
                }) = arguments.get(1)
                {
                    state.next_activity_class = Some(target_class.clone());
                }
                return Ok(None);
            }
            "finish" => return Ok(None),
            "setContentView" if state.composing => return Err(unsupported(reference, opcode)),
            "setContentView" => {
                state.widgets.root = None;
                state.interactions.clear_content();
                match arguments.get(1) {
                    Some(RegisterValue::Instance { id, .. }) if state.widgets.contains(*id) => {
                        state.attached = None;
                        state.root_view = None;
                        state.widgets.root = Some(*id);
                        return Ok(None);
                    }
                    Some(RegisterValue::Instance { id, class_name })
                        if composition::compose_view(dex, class_name) =>
                    {
                        composition::attach(dex, resources, state, call_depth, *id)?;
                        return Ok(None);
                    }
                    Some(RegisterValue::Instance { class_name, .. })
                        if is_android_view_class(dex, class_name) =>
                    {
                        state.attached = None;
                        state.root_view = Some(BasicView::diagnostic_with_operation(
                            "Activity 兼容性提示",
                            format!("{class_name} 没有可用的界面内容"),
                            Some("Activity.setContentView".into()),
                        ));
                        return Ok(None);
                    }
                    Some(RegisterValue::Int(layout_id)) => {
                        state.attached = None;
                        let Some(resources) = resources else {
                            return Err(InterpreterError::InvalidViewArgument);
                        };
                        let Some(layout_bytes) = resources.resolve_layout(*layout_id as u32) else {
                            return Err(InterpreterError::InvalidViewArgument);
                        };
                        let view = inflate_layout(&resources.table, layout_bytes)
                            .map_err(|_| InterpreterError::InvalidViewArgument)?;
                        state.root_view = Some(view);
                        return Ok(None);
                    }
                    _ => return Err(InterpreterError::InvalidViewArgument),
                }
            }
            _ => {}
        }
    }
    if !state.app.starting
        && !state.dispatching
        && matches!(opcode, OP_INVOKE_SUPER | OP_INVOKE_SUPER_RANGE)
    {
        return Ok(None);
    }
    if dynamic
        && method_name == "getCurrentModeType"
        && class_name == "Landroid/app/UiModeManager;"
        && return_type == "I"
    {
        // Desktop compatibility profile uses UI_MODE_TYPE_NORMAL.
        return Ok(Some(RegisterValue::Int(1)));
    }
    if class_name == "Ljava/lang/String;" && method_name == "equals" {
        return Ok(Some(RegisterValue::Int(i32::from(
            matches!(&arguments[..],
            [RegisterValue::String(a),RegisterValue::String(b)] if a==b),
        ))));
    }
    if dynamic
        && matches!(class_name, "Ljava/util/ArrayList;" | "Ljava/util/List;")
        && let [RegisterValue::Instance { id, class_name }, rest @ ..] = arguments.as_slice()
        && class_name == "Ljava/util/ArrayList;"
    {
        let list = &mut state.objects[*id].items;
        let index =
            |value: i32| usize::try_from(value).map_err(|_| InterpreterError::InvalidOperand);
        match (method_name, rest) {
            (
                "toArray",
                [
                    RegisterValue::Instance {
                        id: dest,
                        class_name,
                    },
                ],
            ) if class_name.starts_with("[L") => {
                let copy = list.clone();
                let len = state.objects[*dest].items.len();
                if len < copy.len() {
                    if copy.len() > 65536 - state.array_slots {
                        return Err(InterpreterError::ExecutionLimit);
                    }
                    state.array_slots += copy.len();
                    let array = state.allocate(class_name);
                    if let RegisterValue::Instance { id, .. } = array {
                        state.objects[id].array_slots = copy.len();
                        state.objects[id].items = copy;
                    }
                    return Ok(Some(array));
                }
                let out = &mut state.objects[*dest].items;
                out[..copy.len()].clone_from_slice(&copy);
                if len > copy.len() {
                    out[copy.len()] = RegisterValue::Int(0);
                }
                return Ok(Some(rest[0].clone()));
            }
            ("add", [value]) => {
                list.push(value.clone());
                return Ok(Some(RegisterValue::Int(1)));
            }
            ("size", []) => return Ok(Some(RegisterValue::Int(list.len() as i32))),
            ("isEmpty", []) => return Ok(Some(RegisterValue::Int(i32::from(list.is_empty())))),
            ("get", [RegisterValue::Int(i)]) => {
                return list
                    .get(index(*i)?)
                    .cloned()
                    .map(Some)
                    .ok_or(InterpreterError::InvalidOperand);
            }
            ("remove", [RegisterValue::Int(i)]) if reference.parameter_types == ["I"] => {
                let i = index(*i)?;
                if i >= list.len() {
                    return Err(InterpreterError::InvalidOperand);
                }
                return Ok(Some(list.remove(i)));
            }
            ("set", [RegisterValue::Int(i), value]) => {
                let slot = list
                    .get_mut(index(*i)?)
                    .ok_or(InterpreterError::InvalidOperand)?;
                return Ok(Some(std::mem::replace(slot, value.clone())));
            }
            _ => {}
        }
    }
    if method_name == "<init>"
        && !state.app.starting
        && ((class_name.starts_with("Landroid/") || class_name.starts_with("Landroidx/"))
            || !matches!(arguments.first(), Some(RegisterValue::Instance { .. })))
    {
        return Ok(None);
    }
    let receiver =
        if dynamic && let Some(RegisterValue::Instance { class_name, .. }) = arguments.first() {
            Some(class_name.as_str())
        } else {
            None
        };
    let target = if is_static && state.app.application.is_some() {
        if static_target.is_none() && dex.find_class(class_name).is_some() {
            return Err(unsupported(reference, opcode));
        }
        static_target
    } else {
        receiver
            .and_then(|name| lookup_method(dex, name, reference, false))
            .or_else(|| lookup_method(dex, class_name, reference, is_static))
    };
    if state.app.application.is_some()
        && let Some(method) = target
        && (method.code.is_none() || method.access_flags & 0x500 != 0)
    {
        return Err(unsupported_target(
            reference,
            opcode,
            method.access_flags & 0x100 != 0,
        ));
    }
    if let Some(method) = target.filter(|m| m.code.is_some()) {
        return execute_method(dex, method, call_depth + 1, &arguments, resources, state);
    }
    if dynamic
        && class_name == "Ljava/lang/Object;"
        && method_name == "equals"
        && return_type == "Z"
        && let [left, right] = arguments.as_slice()
    {
        return Ok(Some(RegisterValue::Int(i32::from(left == right))));
    }
    if state.composing || state.app.starting || state.dispatching || state.app.suspended_frames > 0
    {
        return Err(unsupported(reference, opcode));
    }
    Ok(match return_type {
        "V" => None,
        "D" | "J" => Some(RegisterValue::Wide(0)),
        t if t.starts_with('L') || t.starts_with('[') => Some(state.allocate(t)),
        _ => Some(RegisterValue::Int(0)),
    })
}

fn unsupported(reference: &DexMethodReference, opcode: u8) -> InterpreterError {
    unsupported_target(reference, opcode, false)
}

fn unsupported_target(
    reference: &DexMethodReference,
    opcode: u8,
    native: bool,
) -> InterpreterError {
    InterpreterError::UnsupportedMethod {
        native,
        class_name: reference.declaring_class.clone(),
        method_name: reference.name.clone(),
        opcode,
    }
}

fn find_method<'a>(
    dex: &'a DexFile,
    class_name: &str,
    reference: &DexMethodReference,
    is_static: bool,
) -> Option<&'a DexMethod> {
    lookup_method(dex, class_name, reference, is_static).filter(|m| m.code.is_some())
}

fn static_visible(dex: &DexFile, method: &DexMethod, caller: &str, owner: &str) -> bool {
    fn package(class: &str) -> &str {
        class.rsplit_once('/').map_or("", |(name, _)| name)
    }
    let declaring = &method.declaring_class;
    let same_package = package(declaring) == package(caller);
    match method.access_flags & 7 {
        1 => true,
        2 => declaring == caller && declaring == owner,
        4 => same_package || dex.is_subtype(caller, declaring),
        0 => same_package && package(owner) == package(declaring),
        _ => false,
    }
}

// Keep an abstract or native override distinct from an absent declaration.
// Callers that need an executable DEX method use find_method above.
fn lookup_method<'a>(
    dex: &'a DexFile,
    class_name: &str,
    reference: &DexMethodReference,
    is_static: bool,
) -> Option<&'a DexMethod> {
    let mut current = class_name;
    for _ in 0..64 {
        let class = dex.find_class(current)?;
        if let Some(method) = class.methods.iter().find(|m| {
            m.name == reference.name
                && (m.access_flags & 8 != 0) == is_static
                && dex.method_reference(m.method_index).is_some_and(|r| {
                    r.parameter_types == reference.parameter_types
                        && r.return_type == reference.return_type
                })
        }) {
            return Some(method);
        }
        if matches!(reference.name.as_str(), "<init>" | "<clinit>") {
            break;
        }
        current = class.superclass.as_deref()?;
    }
    None
}

fn reference_matches(value: &RegisterValue, dex: &DexFile, ty: &str) -> bool {
    match value {
        RegisterValue::Composer => matches!(
            ty,
            "Landroidx/compose/runtime/Composer;" | "Ljava/lang/Object;"
        ),
        RegisterValue::Instance { class_name, .. } => dex.is_subtype(class_name, ty),
        RegisterValue::String(_) => matches!(
            ty,
            "Ljava/lang/String;" | "Ljava/lang/CharSequence;" | "Ljava/lang/Object;"
        ),
        RegisterValue::BoxedBoolean(_) => {
            matches!(ty, "Ljava/lang/Boolean;" | "Ljava/lang/Object;")
        }
        RegisterValue::BoxedInt(_) => matches!(
            ty,
            "Ljava/lang/Integer;" | "Ljava/lang/Number;" | "Ljava/lang/Object;"
        ),
        RegisterValue::MutableState(_) => matches!(
            ty,
            "Landroidx/compose/runtime/MutableState;"
                | "Landroidx/compose/runtime/State;"
                | "Ljava/lang/Object;"
        ),
        _ => false,
    }
}

fn default_field_value(field_type: &str) -> RegisterValue {
    if matches!(field_type, "J" | "D") {
        RegisterValue::Wide(0)
    } else {
        RegisterValue::Int(0)
    }
}

fn static_field_value(
    state: &mut Execution,
    dex: &DexFile,
    value: crate::dex::StaticValue,
) -> Result<RegisterValue, InterpreterError> {
    use crate::dex::StaticValue;
    Ok(match value {
        StaticValue::Int(n) => RegisterValue::Int(n),
        StaticValue::Wide(n) => RegisterValue::Wide(n),
        StaticValue::String(idx) => state.literal(dex, idx)?,
        StaticValue::Class(idx) => RegisterValue::Class(
            dex.type_descriptor_at(idx)
                .ok_or(InterpreterError::InvalidConstant)?
                .into(),
        ),
        StaticValue::Null => RegisterValue::Int(0),
    })
}

fn is_android_view_class(dex: &DexFile, class_name: &str) -> bool {
    let mut current = class_name;
    for _ in 0..16 {
        if matches!(current, "Landroid/view/View;" | "Landroid/view/ViewGroup;") {
            return true;
        }
        let Some(class) = dex.find_class(current) else {
            return false;
        };
        let Some(superclass) = class.superclass.as_deref() else {
            return false;
        };
        current = superclass;
    }
    false
}

fn descriptor_to_class_name(descriptor: &str) -> Option<String> {
    descriptor
        .strip_prefix('L')
        .and_then(|value| value.strip_suffix(';'))
        .map(|value| value.replace('/', "."))
}

fn literal_word(value: i32) -> RegisterValue {
    if value == 0 {
        RegisterValue::Zero
    } else {
        RegisterValue::Int(value)
    }
}

fn typed_zero(value: RegisterValue, is_ref: bool) -> RegisterValue {
    if is_ref && value == RegisterValue::Int(0) {
        RegisterValue::Null
    } else {
        value
    }
}

// Only an untyped literal can be read as an integer zero. Moves, calls
// and returns retain the distinction until the destination type is known.
fn get_register(
    registers: &[RegisterValue],
    index: usize,
) -> Result<RegisterValue, InterpreterError> {
    match raw_register(registers, index)? {
        RegisterValue::Zero => Ok(RegisterValue::Int(0)),
        value => Ok(value),
    }
}

fn raw_register(
    registers: &[RegisterValue],
    index: usize,
) -> Result<RegisterValue, InterpreterError> {
    registers
        .get(index)
        .cloned()
        .ok_or(InterpreterError::InvalidRegisterAt {
            index,
            size: registers.len(),
            context: None,
        })
}

fn set_register(
    registers: &mut [RegisterValue],
    index: usize,
    value: RegisterValue,
) -> Result<(), InterpreterError> {
    if index >= registers.len() {
        return Err(InterpreterError::InvalidRegisterAt {
            index,
            size: registers.len(),
            context: None,
        });
    }
    let register = &mut registers[index];
    *register = value;
    Ok(())
}

fn wide_value(registers: &[RegisterValue], source: usize) -> Result<i64, InterpreterError> {
    check_pair(registers, source)?;
    match registers[source] {
        RegisterValue::Wide(n) => Ok(n),
        _ => Err(InterpreterError::InvalidOperand),
    }
}

fn copy_register(
    registers: &mut [RegisterValue],
    dest: usize,
    source: usize,
    wide: bool,
) -> Result<(), InterpreterError> {
    if wide {
        let value = wide_value(registers, source)?;
        set_wide(registers, dest, value)
    } else {
        let value = raw_register(registers, source)?;
        set_register(registers, dest, value)
    }
}

fn read_i32_instruction(instructions: &[u16], index: usize) -> Result<i32, InterpreterError> {
    let low = *instructions
        .get(index)
        .ok_or(InterpreterError::InvalidInstruction)?;
    let high = *instructions
        .get(index + 1)
        .ok_or(InterpreterError::InvalidInstruction)?;
    Ok(i32::from_le_bytes([
        low as u8,
        (low >> 8) as u8,
        high as u8,
        (high >> 8) as u8,
    ]))
}

fn branch_target(
    program_counter: usize,
    offset: i32,
    instruction_count: usize,
) -> Result<usize, InterpreterError> {
    let target = (program_counter as i64)
        .checked_add(i64::from(offset))
        .ok_or(InterpreterError::InvalidInstruction)?;
    if target < 0 || target >= instruction_count as i64 {
        return Err(InterpreterError::InvalidInstruction);
    }
    usize::try_from(target).map_err(|_| InterpreterError::InvalidInstruction)
}
