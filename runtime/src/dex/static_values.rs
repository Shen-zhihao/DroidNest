// class_def_item.static_values_off uses a prefix of the declared static fields.
// Missing entries get their type's ordinary zero/null default.
use super::{DexError, DexFieldReference, read_uleb128, usize_from_u32};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StaticValue {
    Int(i32),
    Wide(i64),
    String(u32),
    Class(u32),
    Null,
}

pub(super) fn read(
    data: &[u8],
    offset: u32,
    declared: &[u32],
    fields: &mut [DexFieldReference],
    strings: &[String],
    types: &[String],
) -> Result<(), DexError> {
    let mut cursor = usize_from_u32(offset)?;
    let count = usize_from_u32(read_uleb128(data, &mut cursor)?)?;
    for &idx in declared.get(..count).ok_or(DexError::InvalidClassData)? {
        let field = &mut fields[usize_from_u32(idx)?];
        if field.access_flags.is_none_or(|flags| flags & 8 == 0) {
            return Err(DexError::InvalidClassData);
        }
        let header = *data.get(cursor).ok_or(DexError::InvalidClassData)?;
        cursor += 1;
        let tag = header & 31;
        let arg = header >> 5;
        let ty = field.field_type.as_str();
        let reference = ty.starts_with(['L', '[']);
        let value = match tag {
            0x1e if arg == 0 && reference => StaticValue::Null,
            0x1f if arg <= 1 && ty == "Z" => StaticValue::Int(i32::from(arg)),
            _ => {
                let size = usize::from(arg) + 1;
                let bytes = data
                    .get(cursor..cursor + size)
                    .ok_or(DexError::InvalidClassData)?;
                cursor += size;
                let mut word = [0u8; 8];
                word[..size].copy_from_slice(bytes);
                let bits = u64::from_le_bytes(word);
                let shift = 64 - size * 8;
                let signed = ((bits << shift) as i64) >> shift;
                let idx = bits as u32;
                match (tag, ty) {
                    (0x00, "B") if size == 1 => StaticValue::Int(signed as i32),
                    (0x02, "S") if size <= 2 => StaticValue::Int(signed as i32),
                    (0x03, "C") if size <= 2 => StaticValue::Int(bits as i32),
                    (0x04, "I") if size <= 4 => StaticValue::Int(signed as i32),
                    (0x06, "J") => StaticValue::Wide(signed),
                    // Encoded floating point values omit low zero bytes.
                    (0x10, "F") if size <= 4 => StaticValue::Int((bits << (32 - size * 8)) as i32),
                    (0x11, "D") => StaticValue::Wide((bits << shift) as i64),
                    (0x17, _) if reference && size <= 4 && (idx as usize) < strings.len() => {
                        StaticValue::String(idx)
                    }
                    (0x18, _) if reference && size <= 4 && (idx as usize) < types.len() => {
                        StaticValue::Class(idx)
                    }
                    _ => return Err(DexError::InvalidClassData),
                }
            }
        };
        field.initial_value = Some(value);
    }
    Ok(())
}
