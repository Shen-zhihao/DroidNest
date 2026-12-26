use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fmt;
use std::rc::Rc;

use crate::compose::ComposeBridge;
use crate::dex::{DexCode, DexFile};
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
const OP_UNARY_START: u8 = 0x7b;
const OP_UNARY_END: u8 = 0x8f;
const OP_BINARY_23X_START: u8 = 0x90;
const OP_BINARY_23X_END: u8 = 0xaf;
const OP_BINARY_12X_START: u8 = 0xb0;
const OP_BINARY_12X_END: u8 = 0xcf;
const OP_BINARY_LIT_START: u8 = 0xd0;
const OP_BINARY_LIT_END: u8 = 0xe2;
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
const OP_SGET_WIDE: u8 = 0x61;
const OP_SGET_OBJECT: u8 = 0x62;
const OP_SGET_BOOLEAN: u8 = 0x63;
const OP_SGET_BYTE: u8 = 0x64;
const OP_SGET_CHAR: u8 = 0x65;
const OP_SGET_SHORT: u8 = 0x66;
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecutionContext {
    method: String,
    program_counter: usize,
    opcode: u8,
    register_count: usize,
}

thread_local! {
    static EXECUTION_CONTEXT: RefCell<Option<ExecutionContext>> = const { RefCell::new(None) };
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
    InvalidConstant,
    InvalidMethodReference,
    ExecutionLimit,
    UnsupportedOpcode {
        opcode: u8,
        program_counter: usize,
    },
    UnsupportedMethod {
        class_name: String,
        method_name: String,
        opcode: u8,
    },
    InvalidViewArgument,
    ViewMissing,
}

impl InterpreterError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidRegister => "invalid_register",
            Self::InvalidRegisterAt { .. } => "invalid_register",
            Self::InvalidInstruction => "invalid_instruction",
            Self::InvalidConstant => "invalid_constant",
            Self::InvalidMethodReference => "invalid_method_reference",
            Self::ExecutionLimit => "execution_limit",
            Self::UnsupportedOpcode { .. } => "unsupported_opcode",
            Self::UnsupportedMethod { .. } => "unsupported_method",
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
            Self::InvalidInstruction => write!(formatter, "DEX instruction is truncated"),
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
            } => write!(
                formatter,
                "method {class_name}->{method_name} from opcode 0x{opcode:02x} is not supported by the minimal runtime"
            ),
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
    Int(i32),
    String(String),
    View(BasicView),
    Class(String),
    Instance {
        class_name: String,
        fields: Rc<RefCell<BTreeMap<String, RegisterValue>>>,
    },
    List(Vec<RegisterValue>),
    Intent {
        target_class: Option<String>,
    },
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
    let class_descriptor = format!("L{};", activity_class_name.replace('.', "/"));
    let class = dex
        .find_class(&class_descriptor)
        .ok_or(InterpreterError::InvalidMethodReference)?;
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
    let mut call_trace = Vec::new();
    execute_method(
        dex,
        code,
        activity_class_name,
        0,
        &[],
        resources,
        &mut call_trace,
        false,
        true,
    )
}

#[allow(clippy::too_many_arguments)]
fn execute_method(
    dex: &DexFile,
    code: &DexCode,
    activity_class_name: &str,
    call_depth: u8,
    parameter_values: &[RegisterValue],
    resources: Option<&RuntimeResources>,
    call_trace: &mut Vec<String>,
    compose_content_active: bool,
    root_candidate: bool,
) -> Result<ActivityExecution, InterpreterError> {
    let mut registers = vec![RegisterValue::Object; usize::from(code.registers_size)];
    let parameter_start = usize::from(code.registers_size.saturating_sub(code.ins_size));
    if parameter_values.is_empty() {
        if parameter_start < registers.len() {
            registers[parameter_start] = RegisterValue::Object;
        }
    } else {
        for (offset, value) in parameter_values.iter().enumerate() {
            set_register(&mut registers, parameter_start + offset, value.clone())?;
        }
    }
    let mut pending_result = None;
    let mut root_view = None;
    let mut next_activity_class = None;
    let mut program_counter = 0usize;
    let mut executed_instructions = 0u32;

    while program_counter < code.instructions.len() {
        let instruction = code.instructions[program_counter];
        let opcode = (instruction & 0xff) as u8;
        EXECUTION_CONTEXT.with(|context| {
            *context.borrow_mut() = Some(ExecutionContext {
                method: activity_class_name.to_string(),
                program_counter,
                opcode,
                register_count: usize::from(code.registers_size),
            });
        });
        executed_instructions = executed_instructions.saturating_add(1);
        if executed_instructions > MAX_EXECUTION_INSTRUCTIONS {
            return Err(InterpreterError::ExecutionLimit);
        }
        match opcode {
            OP_NOP => {
                program_counter += 1;
            }
            OP_MOVE | OP_MOVE_OBJECT => {
                let destination = usize::from(((instruction >> 8) & 0x0f) as u8);
                let source = usize::from((instruction >> 12) as u8);
                copy_register(&mut registers, destination, source)?;
                program_counter += 1;
            }
            OP_MOVE_FROM16 | OP_MOVE_OBJECT_FROM16 => {
                let destination = usize::from((instruction >> 8) as u8);
                let source = usize::from(
                    *code
                        .instructions
                        .get(program_counter + 1)
                        .ok_or(InterpreterError::InvalidInstruction)?,
                );
                copy_register(&mut registers, destination, source)?;
                program_counter += 2;
            }
            OP_MOVE_16 | OP_MOVE_OBJECT_16 => {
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
                copy_register(&mut registers, destination, source)?;
                program_counter += 3;
            }
            OP_RETURN_VOID => {
                return Ok(ActivityExecution {
                    root_view: root_view.unwrap_or_else(|| {
                        if root_candidate {
                            diagnostic_view(activity_class_name, call_trace)
                        } else {
                            BasicView::Empty
                        }
                    }),
                    executed_instructions,
                    next_activity_class,
                });
            }
            OP_MOVE_RESULT | OP_MOVE_RESULT_OBJECT | OP_MOVE_RESULT_WIDE => {
                let destination = usize::from((instruction >> 8) as u8);
                let value = pending_result
                    .take()
                    .ok_or(InterpreterError::InvalidInstruction)?;
                set_register(&mut registers, destination, value)?;
                program_counter += 1;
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
                    RegisterValue::Int(i32::from(literal)),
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
                set_register(&mut registers, destination, RegisterValue::Int(literal))?;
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
                set_register(&mut registers, destination, RegisterValue::Int(literal))?;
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
                set_register(&mut registers, destination, RegisterValue::Int(literal))?;
                program_counter += 2;
            }
            OP_CONST_STRING => {
                let destination = usize::from((instruction >> 8) as u8);
                let string_index = *code
                    .instructions
                    .get(program_counter + 1)
                    .ok_or(InterpreterError::InvalidInstruction)?;
                let value = dex
                    .string_at(u32::from(string_index))
                    .ok_or(InterpreterError::InvalidConstant)?;
                set_register(
                    &mut registers,
                    destination,
                    RegisterValue::String(value.to_string()),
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
                let value = dex
                    .string_at(string_index)
                    .ok_or(InterpreterError::InvalidConstant)?;
                set_register(
                    &mut registers,
                    destination,
                    RegisterValue::String(value.to_string()),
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
                let value = if type_descriptor == "Landroid/content/Intent;" {
                    RegisterValue::Intent { target_class: None }
                } else if type_descriptor == "Ljava/util/ArrayList;" {
                    RegisterValue::List(Vec::new())
                } else if type_descriptor.ends_with("ComposeView;") {
                    RegisterValue::View(ComposeBridge::diagnostic())
                } else if type_descriptor.contains("LinearLayout")
                    || type_descriptor.contains("FrameLayout")
                {
                    RegisterValue::View(BasicView::column())
                } else if type_descriptor.contains("TextView") || type_descriptor.contains("Button")
                {
                    RegisterValue::View(BasicView::Text {
                        text: String::new(),
                    })
                } else if type_descriptor.contains("ImageView") {
                    RegisterValue::View(BasicView::Image {
                        system_name: "photo".to_string(),
                    })
                } else if type_descriptor.contains("ScrollView") {
                    RegisterValue::View(BasicView::Scroll {
                        child: Box::new(BasicView::column()),
                        padding: 0,
                    })
                } else {
                    new_instance(type_descriptor.to_string())
                };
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
                let _ = dex
                    .type_descriptor_at(type_index)
                    .ok_or(InterpreterError::InvalidConstant)?;
                let _ = get_register(&registers, register)?;
                program_counter += 2;
            }
            OP_INSTANCE_OF => {
                let destination = usize::from(((instruction >> 8) & 0x0f) as u8);
                set_register(&mut registers, destination, RegisterValue::Int(0))?;
                program_counter += 2;
            }
            OP_ARRAY_LENGTH => {
                let destination = usize::from(((instruction >> 8) & 0x0f) as u8);
                set_register(&mut registers, destination, RegisterValue::Int(0))?;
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
                let field = dex
                    .field_reference(field_index)
                    .ok_or(InterpreterError::InvalidMethodReference)?;
                let field_key = format!(
                    "{}->{}:{}",
                    field.declaring_class, field.name, field.field_type
                );
                if (OP_IGET_START..=OP_IGET_END).contains(&opcode) {
                    let destination = usize::from(((instruction >> 8) & 0x0f) as u8);
                    let object_register = usize::from((instruction >> 12) as u8);
                    let receiver = get_register(&registers, object_register)?;
                    let value = match receiver {
                        RegisterValue::Instance { fields, .. } => fields
                            .borrow()
                            .get(&field_key)
                            .cloned()
                            .unwrap_or_else(|| default_field_value(&field.field_type)),
                        _ => default_field_value(&field.field_type),
                    };
                    set_register(&mut registers, destination, value)?;
                } else {
                    let source_register = usize::from(((instruction >> 8) & 0x0f) as u8);
                    let object_register = usize::from((instruction >> 12) as u8);
                    let value = get_register(&registers, source_register)?;
                    let receiver = get_register(&registers, object_register)?;
                    if let RegisterValue::Instance { fields, .. } = receiver {
                        fields.borrow_mut().insert(field_key, value);
                    }
                }
                program_counter += 2;
            }
            OP_AGET_START..=OP_APUT_END | OP_SPUT_START..=OP_SPUT_END => {
                if (OP_AGET_START..=OP_AGET_END).contains(&opcode) {
                    let destination = usize::from(((instruction >> 8) & 0x0f) as u8);
                    let value = if opcode == 0x46 {
                        RegisterValue::Object
                    } else {
                        RegisterValue::Int(0)
                    };
                    set_register(&mut registers, destination, value)?;
                }
                program_counter += 2;
            }
            OP_UNARY_START..=OP_UNARY_END | OP_BINARY_12X_START..=OP_BINARY_12X_END => {
                let destination = usize::from(((instruction >> 8) >> 4) as u8);
                set_register(&mut registers, destination, RegisterValue::Int(0))?;
                program_counter += 1;
            }
            OP_BINARY_23X_START..=OP_BINARY_23X_END | OP_BINARY_LIT_START..=OP_BINARY_LIT_END => {
                let destination = usize::from((instruction >> 8) as u8);
                set_register(&mut registers, destination, RegisterValue::Int(0))?;
                program_counter += 2;
            }
            OP_SGET | OP_SGET_WIDE | OP_SGET_OBJECT | OP_SGET_BOOLEAN | OP_SGET_BYTE
            | OP_SGET_CHAR | OP_SGET_SHORT => {
                let destination = usize::from((instruction >> 8) as u8);
                let _field_index = code
                    .instructions
                    .get(program_counter + 1)
                    .ok_or(InterpreterError::InvalidInstruction)?;
                let value = if opcode == OP_SGET_OBJECT {
                    RegisterValue::Object
                } else {
                    RegisterValue::Int(0)
                };
                set_register(&mut registers, destination, value)?;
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
            OP_IF_EQ | OP_IF_NE | OP_IF_LT | OP_IF_GE | OP_IF_GT | OP_IF_LE => {
                let left_register = usize::from(((instruction >> 8) & 0x0f) as u8);
                let right_register = usize::from((instruction >> 12) as u8);
                let left = get_register(&registers, left_register)?;
                let right = get_register(&registers, right_register)?;
                let should_branch = match (left, right) {
                    (RegisterValue::Int(left), RegisterValue::Int(right)) => match opcode {
                        OP_IF_EQ => left == right,
                        OP_IF_NE => left != right,
                        OP_IF_LT => left < right,
                        OP_IF_GE => left >= right,
                        OP_IF_GT => left > right,
                        OP_IF_LE => left <= right,
                        _ => false,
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
                    _ => 0,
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
                    _ => 0,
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
            OP_RETURN | OP_RETURN_WIDE | OP_RETURN_OBJECT => {
                return Ok(ActivityExecution {
                    root_view: root_view.unwrap_or_else(|| {
                        if root_candidate {
                            diagnostic_view(activity_class_name, call_trace)
                        } else {
                            BasicView::Empty
                        }
                    }),
                    executed_instructions,
                    next_activity_class,
                });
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
                call_trace.push(format!(
                    "{}->{}",
                    method_reference.declaring_class, method_reference.name
                ));
                let arguments = argument_registers
                    .iter()
                    .map(|register| get_register(&registers, usize::from(*register)))
                    .collect::<Result<Vec<_>, _>>()?;
                pending_result = invoke_bridge(
                    opcode,
                    method_reference.declaring_class.as_str(),
                    method_reference.name.as_str(),
                    method_reference.return_type.as_str(),
                    arguments,
                    BridgeContext {
                        dex,
                        call_depth,
                        call_trace,
                        resources,
                        argument_registers: &argument_registers,
                        registers: &mut registers,
                        root_view: &mut root_view,
                        next_activity_class: &mut next_activity_class,
                        parameter_types: &method_reference.parameter_types,
                        compose_content_active,
                    },
                )?;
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

fn diagnostic_view(activity_class_name: &str, call_trace: &[String]) -> BasicView {
    let first_unsupported_operation = call_trace.get(call_trace.len().saturating_sub(4)).cloned();
    let detail = if call_trace.is_empty() {
        format!(
            "{} 尚未接入当前支持的 Android View 桥接，已显示兼容性提示。",
            activity_class_name
        )
    } else {
        let start = call_trace.len().saturating_sub(4);
        format!(
            "{} 尚未接入当前支持的 Android View 桥接。最近调用 {}。",
            activity_class_name,
            call_trace[start..].join("、")
        )
    };
    BasicView::diagnostic_with_operation("Activity 已启动", detail, first_unsupported_operation)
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
    call_trace: &'a mut Vec<String>,
    resources: Option<&'a RuntimeResources>,
    argument_registers: &'a [u16],
    registers: &'a mut [RegisterValue],
    root_view: &'a mut Option<BasicView>,
    next_activity_class: &'a mut Option<String>,
    parameter_types: &'a [String],
    compose_content_active: bool,
}

fn invoke_bridge(
    opcode: u8,
    class_name: &str,
    method_name: &str,
    return_type: &str,
    arguments: Vec<RegisterValue>,
    bridge: BridgeContext<'_>,
) -> Result<Option<RegisterValue>, InterpreterError> {
    let BridgeContext {
        dex,
        call_depth,
        call_trace,
        resources,
        argument_registers,
        registers,
        root_view,
        next_activity_class,
        parameter_types,
        compose_content_active,
    } = bridge;
    let arguments = arguments
        .into_iter()
        .enumerate()
        .map(|(index, value)| {
            let parameter_word_index =
                if matches!(opcode, OP_INVOKE_STATIC | OP_INVOKE_STATIC_RANGE) {
                    Some(index)
                } else if index > 0 {
                    Some(index - 1)
                } else {
                    None
                };
            let parameter_index = parameter_word_index
                .and_then(|word_index| parameter_index_for_word(word_index, parameter_types));
            if matches!(value, RegisterValue::Object)
                && let Some(parameter_index) = parameter_index
                && let Some(class_name) = parameter_types.get(parameter_index)
            {
                new_instance(class_name.clone())
            } else {
                value
            }
        })
        .collect::<Vec<_>>();
    if (opcode == OP_INVOKE_STATIC || opcode == OP_INVOKE_STATIC_RANGE)
        && class_name == VIEW_FACTORY_CLASS
        && method_name == "text"
    {
        let Some(RegisterValue::String(text)) = arguments.first() else {
            return Err(InterpreterError::InvalidViewArgument);
        };
        return Ok(Some(RegisterValue::View(BasicView::text(text.clone()))));
    }
    if (opcode == OP_INVOKE_STATIC || opcode == OP_INVOKE_STATIC_RANGE)
        && class_name == VIEW_FACTORY_CLASS
    {
        match method_name {
            "button" => {
                let Some(RegisterValue::String(text)) = arguments.first() else {
                    return Err(InterpreterError::InvalidViewArgument);
                };
                return Ok(Some(RegisterValue::View(BasicView::Button {
                    text: text.clone(),
                })));
            }
            "image" => {
                let Some(RegisterValue::String(system_name)) = arguments.first() else {
                    return Err(InterpreterError::InvalidViewArgument);
                };
                return Ok(Some(RegisterValue::View(BasicView::Image {
                    system_name: system_name.clone(),
                })));
            }
            "column" => return Ok(Some(RegisterValue::View(BasicView::column()))),
            "row" => return Ok(Some(RegisterValue::View(BasicView::row()))),
            "scroll" => {
                let Some(RegisterValue::View(child)) = arguments.first() else {
                    return Err(InterpreterError::InvalidViewArgument);
                };
                return Ok(Some(RegisterValue::View(BasicView::Scroll {
                    child: Box::new(child.clone()),
                    padding: 0,
                })));
            }
            _ => {}
        }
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
    if opcode == OP_INVOKE_VIRTUAL
        || opcode == OP_INVOKE_VIRTUAL_RANGE
        || opcode == OP_INVOKE_INTERFACE
    {
        match method_name {
            "getWindow" => {
                return Ok(Some(new_instance("Landroid/view/Window;".to_string())));
            }
            "getDecorView" | "findViewById" | "getChildAt" => {
                return Ok(Some(RegisterValue::View(BasicView::column())));
            }
            "isAttachedToWindow" => return Ok(Some(RegisterValue::Int(1))),
            "getWidth" | "getHeight" => return Ok(Some(RegisterValue::Int(0))),
            "startActivity" => {
                if let Some(RegisterValue::Intent {
                    target_class: Some(target_class),
                }) = arguments.get(1)
                {
                    *next_activity_class = Some(target_class.clone());
                }
                return Ok(None);
            }
            "finish" => return Ok(None),
            "setContentView" => match arguments.get(1) {
                Some(RegisterValue::View(view)) => {
                    if !root_view.as_ref().is_some_and(BasicView::is_diagnostic) {
                        *root_view = Some(view.clone());
                    }
                    return Ok(None);
                }
                Some(RegisterValue::Instance { class_name, .. })
                    if is_android_view_class(dex, class_name) =>
                {
                    if root_view.is_none() {
                        *root_view = Some(BasicView::diagnostic_with_operation(
                            "Compose Runtime",
                            format!("{} 尚未完成 Compose View 内容提取", class_name),
                            Some("Activity.setContentView".to_string()),
                        ));
                    }
                    return Ok(None);
                }
                Some(RegisterValue::Int(layout_id)) => {
                    if root_view.as_ref().is_some_and(BasicView::is_diagnostic) {
                        return Ok(None);
                    }
                    let Some(resources) = resources else {
                        return Err(InterpreterError::InvalidViewArgument);
                    };
                    let Some(layout_bytes) = resources.resolve_layout(*layout_id as u32) else {
                        return Err(InterpreterError::InvalidViewArgument);
                    };
                    let view = inflate_layout(&resources.table, layout_bytes)
                        .map_err(|_| InterpreterError::InvalidViewArgument)?;
                    *root_view = Some(view);
                    return Ok(None);
                }
                _ => return Err(InterpreterError::InvalidViewArgument),
            },
            "addView" => {
                let Some(RegisterValue::View(parent)) = arguments.first() else {
                    return Err(InterpreterError::InvalidViewArgument);
                };
                let Some(RegisterValue::View(child)) = arguments.get(1) else {
                    return Err(InterpreterError::InvalidViewArgument);
                };
                let mut parent = parent.clone();
                if !parent.append_child(child.clone()) {
                    return Err(InterpreterError::InvalidViewArgument);
                }
                if let Some(parent_register) = argument_registers.first() {
                    set_register(
                        registers,
                        usize::from(*parent_register),
                        RegisterValue::View(parent.clone()),
                    )?;
                }
                return Ok(Some(RegisterValue::View(parent)));
            }
            "setText" => {
                let Some(receiver_register) = argument_registers.first() else {
                    return Err(InterpreterError::InvalidViewArgument);
                };
                let Some(value) = arguments.get(1) else {
                    return Err(InterpreterError::InvalidViewArgument);
                };
                let text = match value {
                    RegisterValue::String(text) => text.clone(),
                    RegisterValue::Int(resource_id) => resources
                        .and_then(|table| table.table.resolve_string(*resource_id as u32))
                        .map(str::to_string)
                        .unwrap_or_else(|| format!("resource#{resource_id}")),
                    _ => return Err(InterpreterError::InvalidViewArgument),
                };
                let current = get_register(registers, usize::from(*receiver_register))?;
                let updated = match current {
                    RegisterValue::View(BasicView::Text { .. }) => {
                        RegisterValue::View(BasicView::Text { text })
                    }
                    RegisterValue::View(BasicView::Button { .. }) => {
                        RegisterValue::View(BasicView::Button { text })
                    }
                    _ => return Err(InterpreterError::InvalidViewArgument),
                };
                set_register(registers, usize::from(*receiver_register), updated)?;
                return Ok(None);
            }
            "setOrientation" => {
                let Some(receiver_register) = argument_registers.first() else {
                    return Err(InterpreterError::InvalidViewArgument);
                };
                let Some(RegisterValue::Int(orientation)) = arguments.get(1) else {
                    return Err(InterpreterError::InvalidViewArgument);
                };
                let current = get_register(registers, usize::from(*receiver_register))?;
                let updated = match current {
                    RegisterValue::View(BasicView::Column {
                        children,
                        spacing,
                        padding,
                    }) if *orientation == 0 => RegisterValue::View(BasicView::Row {
                        children,
                        spacing,
                        padding,
                    }),
                    RegisterValue::View(BasicView::Row {
                        children,
                        spacing,
                        padding,
                    }) if *orientation != 0 => RegisterValue::View(BasicView::Column {
                        children,
                        spacing,
                        padding,
                    }),
                    current => current,
                };
                set_register(registers, usize::from(*receiver_register), updated)?;
                return Ok(None);
            }
            "setImageResource" => {
                let Some(receiver_register) = argument_registers.first() else {
                    return Err(InterpreterError::InvalidViewArgument);
                };
                let Some(RegisterValue::Int(resource_id)) = arguments.get(1) else {
                    return Err(InterpreterError::InvalidViewArgument);
                };
                set_register(
                    registers,
                    usize::from(*receiver_register),
                    RegisterValue::View(BasicView::Image {
                        system_name: format!("resource#{resource_id}"),
                    }),
                )?;
                return Ok(None);
            }
            _ => {}
        }
    }
    if (opcode == OP_INVOKE_DIRECT
        || opcode == OP_INVOKE_SUPER
        || opcode == OP_INVOKE_DIRECT_RANGE
        || opcode == OP_INVOKE_SUPER_RANGE)
        && method_name == "<init>"
    {
        return Ok(None);
    }
    if opcode == OP_INVOKE_SUPER || opcode == OP_INVOKE_SUPER_RANGE {
        return Ok(None);
    }
    if class_name == "Ljava/lang/StackTraceElement;" && method_name == "getClassName" {
        return Ok(Some(RegisterValue::String(String::new())));
    }
    if class_name == "Ljava/lang/String;" && method_name == "equals" {
        let equal = matches!(
            (arguments.first(), arguments.get(1)),
            (Some(RegisterValue::String(left)), Some(RegisterValue::String(right)))
                if left == right
        );
        return Ok(Some(RegisterValue::Int(i32::from(equal))));
    }
    if class_name == "LV1/i;"
        && return_type == "V"
        && matches!(method_name, "b" | "c" | "d" | "e" | "g" | "h")
    {
        return Ok(None);
    }
    if class_name == "LM/G0;" && method_name == "K" && return_type == "V" {
        return Ok(None);
    }
    if (class_name == "Ljava/util/ArrayList;" || class_name == "Ljava/util/List;")
        && let Some(list) = arguments.first().and_then(|value| match value {
            RegisterValue::List(list) => Some(list.clone()),
            RegisterValue::Instance { class_name, .. } if class_name == "Ljava/util/ArrayList;" => {
                Some(Vec::new())
            }
            _ => None,
        })
    {
        let receiver_register = argument_registers.first().copied();
        let mut updated = list;
        let index = arguments.get(1).and_then(|value| match value {
            RegisterValue::Int(value) if *value >= 0 => usize::try_from(*value).ok(),
            _ => None,
        });
        let result = match method_name {
            "add" => {
                if let Some(value) = arguments.get(1) {
                    updated.push(value.clone());
                }
                Some(RegisterValue::Int(1))
            }
            "isEmpty" => Some(RegisterValue::Int(i32::from(updated.is_empty()))),
            "size" => Some(RegisterValue::Int(updated.len() as i32)),
            "get" => index.and_then(|index| updated.get(index).cloned()),
            "remove" => index.and_then(|index| {
                if index < updated.len() {
                    Some(updated.remove(index))
                } else {
                    None
                }
            }),
            "set" => index.and_then(|index| {
                let value = arguments.get(2)?.clone();
                if index < updated.len() {
                    Some(std::mem::replace(&mut updated[index], value))
                } else {
                    None
                }
            }),
            _ => None,
        };
        if let Some(receiver_register) = receiver_register {
            set_register(
                registers,
                usize::from(receiver_register),
                RegisterValue::List(updated),
            )?;
        }
        if result.is_some() || matches!(method_name, "add" | "isEmpty" | "size") {
            return Ok(result);
        }
    }
    if class_name == "Ljava/util/Iterator;" && method_name == "hasNext" {
        return Ok(Some(RegisterValue::Int(0)));
    }
    if class_name == "Ljava/util/Iterator;" && method_name == "next" {
        return Ok(Some(RegisterValue::Object));
    }
    if class_name.contains("androidx/compose") {
        let text = arguments.first().and_then(|value| match value {
            RegisterValue::String(text) => Some(text.as_str()),
            _ => None,
        });
        let is_static = matches!(opcode, OP_INVOKE_STATIC | OP_INVOKE_STATIC_RANGE);
        if let Some(view) = ComposeBridge::direct_text_call(
            class_name,
            is_static,
            return_type,
            parameter_types,
            method_name,
            text,
            compose_content_active,
        ) {
            if !root_view.as_ref().is_some_and(BasicView::is_diagnostic) {
                if let Some(root) = root_view.as_mut() {
                    if !root.append_child(view.clone()) {
                        *root = view.clone();
                    }
                } else {
                    *root_view = Some(view.clone());
                }
            }
            return Ok(Some(RegisterValue::View(view)));
        }
        *root_view = Some(ComposeBridge::diagnostic_for(format!(
            "{}->{}",
            class_name, method_name
        )));
        return Ok(Some(RegisterValue::Object));
    }
    if method_name == "setContent" {
        if call_depth < 8
            && let Some(RegisterValue::Instance { class_name, .. }) = arguments.get(1)
            && let Some(class) = dex.find_class(class_name)
        {
            let lambda_method = ["invoke", "invokeSuspend", "m"]
                .iter()
                .find_map(|name| class.find_method(name));
            if let Some(lambda_method) = lambda_method
                && let Some(lambda_code) = lambda_method.code.as_ref()
            {
                let mut lambda_arguments = vec![new_instance(class_name.clone())];
                while lambda_arguments.len() < usize::from(lambda_code.ins_size) {
                    lambda_arguments.push(RegisterValue::Object);
                }
                let owner_class_name =
                    descriptor_to_class_name(class_name).unwrap_or_else(|| class_name.to_string());
                match execute_method(
                    dex,
                    lambda_code,
                    &owner_class_name,
                    call_depth + 1,
                    &lambda_arguments,
                    resources,
                    call_trace,
                    true,
                    true,
                ) {
                    Ok(execution) => {
                        if !execution.root_view.is_empty()
                            && (execution.root_view.is_diagnostic()
                                || !root_view.as_ref().is_some_and(BasicView::is_diagnostic))
                        {
                            *root_view = Some(execution.root_view);
                        }
                        return Ok(None);
                    }
                    Err(error) => {
                        *root_view = Some(BasicView::diagnostic_with_operation(
                            "Compose Runtime",
                            format!("{}->setContent 执行失败：{error}", class_name),
                            Some(format!("{}->setContent", class_name)),
                        ));
                        return Ok(None);
                    }
                }
            }
        }
        *root_view = Some(ComposeBridge::diagnostic_for(format!(
            "{}->{}",
            class_name, method_name
        )));
        return Ok(Some(RegisterValue::Object));
    }
    let dispatch_class_name = if (opcode == OP_INVOKE_VIRTUAL
        || opcode == OP_INVOKE_VIRTUAL_RANGE
        || opcode == OP_INVOKE_INTERFACE)
        && let Some(RegisterValue::Instance { class_name, .. }) = arguments.first()
        && dex
            .find_class(class_name)
            .and_then(|class| class.find_method(method_name))
            .filter(|method| method.access_flags & 0x0008 == 0)
            .and_then(|method| method.code.as_ref())
            .is_some()
    {
        class_name.clone()
    } else {
        class_name.to_string()
    };
    let has_internal_code = dex
        .find_class(dispatch_class_name.as_str())
        .and_then(|class| class.find_method(method_name))
        .and_then(|method| method.code.as_ref())
        .is_some();
    if call_depth >= 8 && has_internal_code {
        return Err(InterpreterError::ExecutionLimit);
    }
    if call_depth < 8
        && let Some(class) = dex.find_class(dispatch_class_name.as_str())
        && let Some(method) = class.find_method(method_name)
        && let Some(code) = method.code.as_ref()
    {
        let owner_class_name = descriptor_to_class_name(dispatch_class_name.as_str())
            .unwrap_or_else(|| dispatch_class_name.clone());
        let opcode_has_receiver = !matches!(opcode, OP_INVOKE_STATIC | OP_INVOKE_STATIC_RANGE);
        let nested_arguments = if method.access_flags & 0x0008 != 0 && opcode_has_receiver {
            arguments.get(1..).unwrap_or(&[])
        } else {
            arguments.as_slice()
        };
        let nested = match execute_method(
            dex,
            code,
            &owner_class_name,
            call_depth + 1,
            nested_arguments,
            resources,
            call_trace,
            compose_content_active,
            false,
        ) {
            Ok(nested) => nested,
            Err(error) => {
                let operation = format!("{}->{}", dispatch_class_name, method_name);
                *root_view = Some(BasicView::diagnostic_with_operation(
                    "Activity 已启动",
                    format!("{operation} 执行失败：{error}"),
                    Some(operation),
                ));
                return Ok(Some(RegisterValue::Object));
            }
        };
        if !nested.root_view.is_empty()
            && (nested.root_view.is_diagnostic()
                || !root_view.as_ref().is_some_and(BasicView::is_diagnostic))
        {
            *root_view = Some(nested.root_view);
        }
        if nested.next_activity_class.is_some() {
            *next_activity_class = nested.next_activity_class;
        }
        return Ok(Some(RegisterValue::Object));
    }
    if matches!(
        opcode,
        OP_INVOKE_DIRECT
            | OP_INVOKE_SUPER
            | OP_INVOKE_STATIC
            | OP_INVOKE_VIRTUAL
            | OP_INVOKE_INTERFACE
            | OP_INVOKE_VIRTUAL_RANGE
            | OP_INVOKE_SUPER_RANGE
            | OP_INVOKE_DIRECT_RANGE
            | OP_INVOKE_STATIC_RANGE
            | OP_INVOKE_INTERFACE_RANGE
    ) {
        return Ok(match return_type {
            "V" => None,
            return_type if return_type.starts_with('L') || return_type.starts_with('[') => {
                Some(new_instance(return_type.to_string()))
            }
            _ => Some(RegisterValue::Int(0)),
        });
    }
    Err(InterpreterError::UnsupportedMethod {
        class_name: class_name.to_string(),
        method_name: method_name.to_string(),
        opcode,
    })
}

fn parameter_index_for_word(word_index: usize, parameter_types: &[String]) -> Option<usize> {
    let mut current_word = 0usize;
    for (parameter_index, parameter_type) in parameter_types.iter().enumerate() {
        let width = if parameter_type == "J" || parameter_type == "D" {
            2
        } else {
            1
        };
        if word_index < current_word + width {
            return Some(parameter_index);
        }
        current_word += width;
    }
    None
}

fn new_instance(class_name: String) -> RegisterValue {
    RegisterValue::Instance {
        class_name,
        fields: Rc::new(RefCell::new(BTreeMap::new())),
    }
}

fn default_field_value(field_type: &str) -> RegisterValue {
    if field_type == "Z"
        || field_type == "B"
        || field_type == "C"
        || field_type == "S"
        || field_type == "I"
        || field_type == "J"
        || field_type == "F"
        || field_type == "D"
    {
        RegisterValue::Int(0)
    } else {
        RegisterValue::Object
    }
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

fn get_register(
    registers: &[RegisterValue],
    index: usize,
) -> Result<RegisterValue, InterpreterError> {
    registers
        .get(index)
        .cloned()
        .ok_or(InterpreterError::InvalidRegisterAt {
            index,
            size: registers.len(),
            context: current_execution_context(),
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
            context: current_execution_context(),
        });
    }
    let register = &mut registers[index];
    *register = value;
    Ok(())
}

fn copy_register(
    registers: &mut [RegisterValue],
    destination: usize,
    source: usize,
) -> Result<(), InterpreterError> {
    let value = registers
        .get(source)
        .cloned()
        .ok_or(InterpreterError::InvalidRegisterAt {
            index: source,
            size: registers.len(),
            context: current_execution_context(),
        })?;
    set_register(registers, destination, value)
}

fn current_execution_context() -> Option<ExecutionContext> {
    EXECUTION_CONTEXT.with(|context| context.borrow().clone())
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
