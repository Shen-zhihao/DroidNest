// DEX uses raw 32-bit words for int/float and register pairs for long/double.
use super::{InterpreterError, RegisterValue, get_register, set_register, set_wide, wide_value};
use RegisterValue::{Int, Wide};

fn int(regs: &[RegisterValue], index: usize) -> Result<i32, InterpreterError> {
    match get_register(regs, index)? {
        Int(n) => Ok(n),
        _ => Err(InterpreterError::InvalidOperand),
    }
}

fn float(n: f32) -> RegisterValue {
    Int(n.to_bits() as i32)
}
fn double(n: f64) -> RegisterValue {
    Wide(n.to_bits() as i64)
}

pub(super) fn apply(regs: &mut [RegisterValue], words: &[u16]) -> Result<usize, InterpreterError> {
    let op = words[0] as u8;
    let a = usize::from(words[0] >> 8);
    let two_addr = (0xb0..=0xcf).contains(&op);
    let unary = (0x7b..=0x8f).contains(&op);
    let (dest, left, right, width) = if two_addr {
        (a & 15, a & 15, a >> 4, 1)
    } else if unary {
        (a & 15, a >> 4, 0, 1)
    } else {
        let bc = *words.get(1).ok_or(InterpreterError::InvalidInstruction)?;
        (a, usize::from(bc & 255), usize::from(bc >> 8), 2)
    };
    let i = |r| int(regs, r);
    let j = |r| wide_value(regs, r);
    let f = |r| i(r).map(|n| f32::from_bits(n as u32));
    let d = |r| j(r).map(|n| f64::from_bits(n as u64));
    let value = match if two_addr { op - 0x20 } else { op } {
        0x2d..=0x30 => {
            let result = if op < 0x2f {
                f(left)?.partial_cmp(&f(right)?)
            } else {
                d(left)?.partial_cmp(&d(right)?)
            };
            Int(result
                .map(|v| v as i32)
                .unwrap_or(if op == 0x2d || op == 0x2f { -1 } else { 1 }))
        }
        0x31 => Int(j(left)?.cmp(&j(right)?) as i32),
        0x7b => Int(i(left)?.wrapping_neg()),
        0x7c => Int(!i(left)?),
        0x7d => Wide(j(left)?.wrapping_neg()),
        0x7e => Wide(!j(left)?),
        0x7f => float(-f(left)?),
        0x80 => double(-d(left)?),
        0x81 => Wide(i64::from(i(left)?)),
        0x82 => float(i(left)? as f32),
        0x83 => double(f64::from(i(left)?)),
        0x84 => Int(j(left)? as i32),
        0x85 => float(j(left)? as f32),
        0x86 => double(j(left)? as f64),
        0x87 => Int(f(left)? as i32),
        0x88 => Wide(f(left)? as i64),
        0x89 => double(f64::from(f(left)?)),
        0x8a => Int(d(left)? as i32),
        0x8b => Wide(d(left)? as i64),
        0x8c => float(d(left)? as f32),
        0x8d => Int(i(left)? as i8 as i32),
        0x8e => Int(i(left)? as u16 as i32),
        0x8f => Int(i(left)? as i16 as i32),
        0x9b => Wide(j(left)?.wrapping_add(j(right)?)),
        0x9c => Wide(j(left)?.wrapping_sub(j(right)?)),
        0x9d => Wide(j(left)?.wrapping_mul(j(right)?)),
        0x9e | 0x9f if j(right)? == 0 => return Err(InterpreterError::DivisionByZero),
        0x9e => Wide(j(left)?.wrapping_div(j(right)?)),
        0x9f => Wide(j(left)?.wrapping_rem(j(right)?)),
        0xa0 => Wide(j(left)? & j(right)?),
        0xa1 => Wide(j(left)? | j(right)?),
        0xa2 => Wide(j(left)? ^ j(right)?),
        0xa3 => Wide(j(left)?.wrapping_shl(i(right)? as u32)),
        0xa4 => Wide(j(left)?.wrapping_shr(i(right)? as u32)),
        0xa5 => Wide((j(left)? as u64).wrapping_shr(i(right)? as u32) as i64),
        0xa6 => float(f(left)? + f(right)?),
        0xa7 => float(f(left)? - f(right)?),
        0xa8 => float(f(left)? * f(right)?),
        0xa9 => float(f(left)? / f(right)?),
        0xaa => float(f(left)? % f(right)?),
        0xab => double(d(left)? + d(right)?),
        0xac => double(d(left)? - d(right)?),
        0xad => double(d(left)? * d(right)?),
        0xae => double(d(left)? / d(right)?),
        0xaf => double(d(left)? % d(right)?),
        _ => return Err(InterpreterError::InvalidInstruction),
    };
    if let Wide(n) = value {
        set_wide(regs, dest, n)?;
    } else {
        set_register(regs, dest, value)?;
    }
    Ok(width)
}

pub(super) fn java(class: &str, method: &str, args: &[RegisterValue]) -> Option<RegisterValue> {
    match (class, method, args) {
        ("Ljava/lang/Float;", "isNaN", [Int(bits)]) => {
            Some(Int(i32::from(f32::from_bits(*bits as u32).is_nan())))
        }
        ("Ljava/lang/Float;", "intBitsToFloat" | "floatToRawIntBits", [Int(bits)]) => {
            Some(Int(*bits))
        }
        ("Ljava/lang/Math;", "sqrt", [Wide(bits), RegisterValue::WideHigh]) => {
            Some(double(f64::from_bits(*bits as u64).sqrt()))
        }
        ("Ljava/lang/Math;", op @ ("max" | "min"), [Int(a), Int(b)]) => {
            let (x, y) = (f32::from_bits(*a as u32), f32::from_bits(*b as u32));
            Some(float(if x.is_nan() || y.is_nan() {
                f32::NAN
            } else if op == "max" {
                x.max(y)
            } else {
                x.min(y)
            }))
        }
        _ => None,
    }
}

pub(super) fn integer_op(
    registers: &mut [RegisterValue],
    instructions: &[u16],
) -> Result<usize, InterpreterError> {
    let word = instructions[0];
    let opcode = word as u8;
    let byte = usize::from(word >> 8);
    let a = byte & 15;
    let b = byte >> 4;
    let operand = || {
        instructions
            .get(1)
            .copied()
            .ok_or(InterpreterError::InvalidInstruction)
    };
    let int = |index| int(registers, index);
    // 23x and 22b have byte-sized registers. 12x and 22s use two nibbles.
    let (op, dest, lhs, rhs, width) = match opcode {
        0x90..=0x9a => (
            opcode - 0x90,
            byte,
            int(usize::from(operand()? & 255))?,
            int(usize::from(operand()? >> 8))?,
            2,
        ),
        0xb0..=0xba => (opcode - 0xb0, a, int(a)?, int(b)?, 1),
        0xd0..=0xd7 => (opcode - 0xd0, a, int(b)?, i32::from(operand()? as i16), 2),
        _ => (
            opcode - 0xd8,
            byte,
            int(usize::from(operand()? & 255))?,
            i32::from((operand()? >> 8) as i8),
            2,
        ),
    };
    let value = match op {
        0 => lhs.wrapping_add(rhs),
        1 if opcode >= 0xd0 => rhs.wrapping_sub(lhs),
        1 => lhs.wrapping_sub(rhs),
        2 => lhs.wrapping_mul(rhs),
        3 | 4 if rhs == 0 => return Err(InterpreterError::DivisionByZero),
        3 => lhs.wrapping_div(rhs),
        4 => lhs.wrapping_rem(rhs),
        5 => lhs & rhs,
        6 => lhs | rhs,
        7 => lhs ^ rhs,
        8 => lhs.wrapping_shl(rhs as u32),
        9 => lhs.wrapping_shr(rhs as u32),
        10 => (lhs as u32).wrapping_shr(rhs as u32) as i32,
        _ => return Err(InterpreterError::InvalidInstruction),
    };
    set_register(registers, dest, RegisterValue::Int(value))?;
    Ok(width)
}
