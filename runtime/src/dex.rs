use std::fmt;

mod static_values;
pub(crate) use static_values::StaticValue;

const HEADER_SIZE: usize = 0x70;
const NO_INDEX: u32 = 0xffff_ffff;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DexError {
    TooShort,
    InvalidMagic,
    InvalidHeader(String),
    OutOfBounds(String),
    InvalidLeb128,
    InvalidString,
    InvalidIndex(String),
    InvalidClassData,
    InvalidCodeItem,
}

impl fmt::Display for DexError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooShort => write!(formatter, "DEX file is shorter than its header"),
            Self::InvalidMagic => write!(formatter, "DEX file magic is invalid"),
            Self::InvalidHeader(detail) => write!(formatter, "DEX header is invalid: {detail}"),
            Self::OutOfBounds(detail) => write!(formatter, "DEX data is out of bounds: {detail}"),
            Self::InvalidLeb128 => write!(formatter, "DEX contains an invalid ULEB128 value"),
            Self::InvalidString => write!(formatter, "DEX contains an invalid string"),
            Self::InvalidIndex(detail) => write!(formatter, "DEX index is invalid: {detail}"),
            Self::InvalidClassData => write!(formatter, "DEX class data is invalid"),
            Self::InvalidCodeItem => write!(formatter, "DEX code item is invalid"),
        }
    }
}

impl std::error::Error for DexError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DexFile {
    pub version: String,
    pub classes: Vec<DexClass>,
    pub method_count: u32,
    method_references: Vec<DexMethodReference>,
    field_references: Vec<DexFieldReference>,
    strings: Vec<String>,
    type_descriptors: Vec<String>,
}

impl DexFile {
    pub fn parse(data: &[u8]) -> Result<Self, DexError> {
        if data.len() < HEADER_SIZE {
            return Err(DexError::TooShort);
        }
        validate_magic(data)?;

        let file_size = usize_from_u32(u32_at(data, 0x20)?)?;
        if file_size < HEADER_SIZE || file_size > data.len() {
            return Err(DexError::InvalidHeader(
                "file size does not fit the input".to_string(),
            ));
        }
        let data = &data[..file_size];
        if u32_at(data, 0x24)? as usize != HEADER_SIZE {
            return Err(DexError::InvalidHeader(
                "header size is not 0x70".to_string(),
            ));
        }
        if u32_at(data, 0x28)? != 0x1234_5678 {
            return Err(DexError::InvalidHeader(
                "only little-endian DEX files are supported".to_string(),
            ));
        }

        let string_ids_size = u32_at(data, 0x38)?;
        let string_ids_off = u32_at(data, 0x3c)?;
        let type_ids_size = u32_at(data, 0x40)?;
        let type_ids_off = u32_at(data, 0x44)?;
        let proto_ids_size = u32_at(data, 0x48)?;
        let proto_ids_off = u32_at(data, 0x4c)?;
        let field_ids_size = u32_at(data, 0x50)?;
        let field_ids_off = u32_at(data, 0x54)?;
        let method_ids_size = u32_at(data, 0x58)?;
        let method_ids_off = u32_at(data, 0x5c)?;
        let class_defs_size = u32_at(data, 0x60)?;
        let class_defs_off = u32_at(data, 0x64)?;
        let data_size = u32_at(data, 0x68)?;
        let data_off = u32_at(data, 0x6c)?;

        let data_end = checked_range(data, data_off, data_size, 1, "data section")?.end;
        if data_off != 0 && data_size == 0 {
            return Err(DexError::InvalidHeader(
                "data section has an empty size".to_string(),
            ));
        }
        let string_id_range =
            checked_range(data, string_ids_off, string_ids_size, 4, "string ids")?;
        let type_id_range = checked_range(data, type_ids_off, type_ids_size, 4, "type ids")?;
        let proto_id_range = checked_range(data, proto_ids_off, proto_ids_size, 12, "proto ids")?;
        let field_id_range = checked_range(data, field_ids_off, field_ids_size, 8, "field ids")?;
        let method_id_range =
            checked_range(data, method_ids_off, method_ids_size, 8, "method ids")?;
        let class_def_range =
            checked_range(data, class_defs_off, class_defs_size, 32, "class defs")?;
        for range in [
            &string_id_range,
            &type_id_range,
            &proto_id_range,
            &field_id_range,
            &method_id_range,
            &class_def_range,
        ] {
            if range.end > data_end && data_off != 0 {
                return Err(DexError::OutOfBounds(
                    "table extends beyond the data section".to_string(),
                ));
            }
        }

        let strings = read_strings(data, string_id_range, data)?;
        let type_descriptors = read_type_descriptors(data, type_id_range, &strings)?;
        let proto_ids = read_proto_ids(data, &proto_id_range, &strings, &type_descriptors)?;
        let method_ids = read_method_ids(
            data,
            method_id_range,
            proto_ids.len(),
            &strings,
            &type_descriptors,
        )?;
        let field_ids = read_field_ids(data, field_id_range, &strings, &type_descriptors)?;
        let method_references = method_ids
            .iter()
            .map(|method| {
                Ok(DexMethodReference {
                    declaring_class: type_descriptors
                        .get(usize::from(method.class_idx))
                        .cloned()
                        .ok_or_else(|| DexError::InvalidIndex("method class".to_string()))?,
                    name: strings
                        .get(usize_from_u32(method.name_idx)?)
                        .cloned()
                        .ok_or_else(|| DexError::InvalidIndex("method name".to_string()))?,
                    return_type: proto_ids
                        .get(usize::from(method.proto_idx))
                        .and_then(|proto| {
                            type_descriptors.get(usize_from_u32(proto.return_type_idx).ok()?)
                        })
                        .cloned()
                        .ok_or_else(|| DexError::InvalidIndex("method return type".to_string()))?,
                    parameter_types: proto_ids
                        .get(usize::from(method.proto_idx))
                        .map(|proto| proto.parameter_types.clone())
                        .ok_or_else(|| DexError::InvalidIndex("method prototype".to_string()))?,
                })
            })
            .collect::<Result<Vec<_>, DexError>>()?;
        let mut field_references = field_ids
            .iter()
            .map(|field| {
                Ok(DexFieldReference {
                    access_flags: None,
                    initial_value: None,
                    declaring_class: type_descriptors
                        .get(usize::from(field.class_idx))
                        .cloned()
                        .ok_or_else(|| DexError::InvalidIndex("field class".to_string()))?,
                    name: strings
                        .get(usize_from_u32(field.name_idx)?)
                        .cloned()
                        .ok_or_else(|| DexError::InvalidIndex("field name".to_string()))?,
                    field_type: type_descriptors
                        .get(usize::from(field.type_idx))
                        .cloned()
                        .ok_or_else(|| DexError::InvalidIndex("field type".to_string()))?,
                })
            })
            .collect::<Result<Vec<_>, DexError>>()?;
        let classes = read_classes(
            data,
            class_def_range,
            &mut field_references,
            &type_descriptors,
            &method_ids,
            &strings,
        )?;

        Ok(Self {
            version: String::from_utf8_lossy(&data[4..7]).into_owned(),
            classes,
            method_count: method_ids.len() as u32,
            method_references,
            field_references,
            strings,
            type_descriptors,
        })
    }

    pub fn find_class(&self, descriptor: &str) -> Option<&DexClass> {
        self.classes
            .iter()
            .find(|class| class.descriptor == descriptor)
    }

    pub(crate) fn is_subtype(&self, source: &str, target: &str) -> bool {
        let mut work = vec![source];
        let mut seen = std::collections::BTreeSet::new();
        while let Some(name) = work.pop() {
            if name == target || target == "Ljava/lang/Object;" {
                return true;
            }
            if seen.len() >= 64 || !seen.insert(name) {
                continue;
            }
            if let Some(class) = self.find_class(name) {
                if let Some(parent) = class.superclass.as_deref() {
                    work.push(parent);
                }
                work.extend(class.interfaces.iter().map(String::as_str));
            } else if let Some(parent) = framework_superclass(name) {
                work.push(parent);
            }
        }
        false
    }

    pub fn method_reference(&self, method_index: u32) -> Option<&DexMethodReference> {
        self.method_references
            .get(usize::try_from(method_index).ok()?)
    }

    pub(crate) fn volatile_reference(&self, owner: &str, ty: &str, name: &str) -> Option<u32> {
        if !ty.starts_with('L') && !ty.starts_with('[') {
            return None;
        }
        let index = self.field_references.iter().position(|field| {
            field.declaring_class == owner
                && field.field_type == ty
                && field.name == name
                && field.access_flags.is_some_and(|flags| flags & 0x48 == 0x40)
        })?;
        u32::try_from(index).ok()
    }

    pub fn field_reference(&self, field_index: u32) -> Option<&DexFieldReference> {
        self.field_references
            .get(usize::try_from(field_index).ok()?)
    }

    // A reference through a subclass can name a field declared on a parent.
    // Use that declaration's index as the heap key, including for field updaters.
    pub(crate) fn resolve_field(&self, index: u32) -> Option<(u32, &DexFieldReference)> {
        let reference = self.field_reference(index)?;
        if reference.access_flags.is_some() {
            return Some((index, reference));
        }
        let mut class = self.find_class(&reference.declaring_class);
        for _ in 0..64 {
            let Some(child) = class else { break };
            let Some(parent) = child
                .superclass
                .as_deref()
                .and_then(|name| self.find_class(name))
            else {
                break;
            };
            for &idx in &parent.fields {
                let field = self.field_reference(idx)?;
                if field.name == reference.name && field.field_type == reference.field_type {
                    return Some((idx, field));
                }
            }
            class = Some(parent);
        }
        Some((index, reference))
    }

    pub fn string_at(&self, string_index: u32) -> Option<&str> {
        self.strings
            .get(usize::try_from(string_index).ok()?)
            .map(String::as_str)
    }

    pub fn type_descriptor_at(&self, type_index: u32) -> Option<&str> {
        self.type_descriptors
            .get(usize::try_from(type_index).ok()?)
            .map(String::as_str)
    }

    pub(crate) fn contains_type(&self, name: &str) -> bool {
        self.type_descriptors.iter().any(|ty| ty == name)
    }
}

// Platform classes are normally absent from the APK's class definitions.
fn framework_superclass(name: &str) -> Option<&'static str> {
    match name {
        "Landroid/app/Activity;" => Some("Landroid/view/ContextThemeWrapper;"),
        "Landroid/app/Application;" | "Landroid/view/ContextThemeWrapper;" => {
            Some("Landroid/content/ContextWrapper;")
        }
        "Landroid/content/ContextWrapper;" => Some("Landroid/content/Context;"),
        "Landroid/widget/Button;" | "Landroidx/appcompat/widget/AppCompatTextView;" => {
            Some("Landroid/widget/TextView;")
        }
        "Lcom/google/android/material/button/MaterialButton;" => Some("Landroid/widget/Button;"),
        "Landroid/widget/ScrollView;" => Some("Landroid/widget/FrameLayout;"),
        "Landroid/widget/LinearLayout;" | "Landroid/widget/FrameLayout;" => {
            Some("Landroid/view/ViewGroup;")
        }
        "Landroid/widget/TextView;" | "Landroid/widget/ImageView;" | "Landroid/view/ViewGroup;" => {
            Some("Landroid/view/View;")
        }
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DexMethodReference {
    pub declaring_class: String,
    pub name: String,
    pub return_type: String,
    pub parameter_types: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DexFieldReference {
    pub access_flags: Option<u32>,
    pub(crate) initial_value: Option<StaticValue>,
    pub declaring_class: String,
    pub name: String,
    pub field_type: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DexClass {
    pub descriptor: String,
    pub superclass: Option<String>,
    pub interfaces: Vec<String>,
    pub access_flags: u32,
    pub methods: Vec<DexMethod>,
    fields: Vec<u32>,
}

impl DexClass {
    pub fn find_method(&self, name: &str) -> Option<&DexMethod> {
        self.methods.iter().find(|method| method.name == name)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DexMethod {
    pub method_index: u32,
    pub declaring_class: String,
    pub name: String,
    pub access_flags: u32,
    pub code: Option<DexCode>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DexCode {
    pub registers_size: u16,
    pub ins_size: u16,
    pub outs_size: u16,
    pub instructions: Vec<u16>,
}

#[derive(Debug, Clone, Copy)]
struct MethodId {
    class_idx: u16,
    proto_idx: u16,
    name_idx: u32,
}

#[derive(Debug, Clone, Copy)]
struct FieldId {
    class_idx: u16,
    type_idx: u16,
    name_idx: u32,
}

#[derive(Debug, Clone)]
struct ProtoId {
    return_type_idx: u32,
    parameter_types: Vec<String>,
}

fn validate_magic(data: &[u8]) -> Result<(), DexError> {
    if data.get(0..4) != Some(b"dex\n")
        || data
            .get(4..7)
            .is_none_or(|version| version.iter().any(|byte| !byte.is_ascii_digit()))
        || data.get(7) != Some(&0)
    {
        return Err(DexError::InvalidMagic);
    }
    Ok(())
}

fn read_strings(
    data: &[u8],
    range: std::ops::Range<usize>,
    string_data: &[u8],
) -> Result<Vec<String>, DexError> {
    let count = range.len() / 4;
    let mut strings = Vec::with_capacity(count);
    for index in 0..count {
        let offset = u32_at(data, range.start + index * 4)?;
        strings.push(read_string(string_data, offset)?);
    }
    Ok(strings)
}

fn read_type_descriptors(
    data: &[u8],
    range: std::ops::Range<usize>,
    strings: &[String],
) -> Result<Vec<String>, DexError> {
    let count = range.len() / 4;
    let mut descriptors = Vec::with_capacity(count);
    for index in 0..count {
        let string_index = u32_at(data, range.start + index * 4)?;
        descriptors.push(
            strings
                .get(usize_from_u32(string_index)?)
                .cloned()
                .ok_or_else(|| DexError::InvalidIndex("type descriptor string".to_string()))?,
        );
    }
    Ok(descriptors)
}

fn read_type_list(data: &[u8], offset: u32, types: &[String]) -> Result<Vec<String>, DexError> {
    if offset == 0 {
        return Ok(Vec::new());
    }
    if !offset.is_multiple_of(4) {
        return Err(DexError::InvalidHeader("unaligned type list".into()));
    }
    let count = u32_at(data, usize_from_u32(offset)?)?;
    let first = offset.checked_add(4).ok_or(DexError::InvalidClassData)?;
    let range = checked_range(data, first, count, 2, "type list")?;
    range
        .step_by(2)
        .map(|pos| {
            types
                .get(usize::from(u16_at(data, pos)?))
                .cloned()
                .ok_or_else(|| DexError::InvalidIndex("type list".into()))
        })
        .collect()
}

fn read_proto_ids(
    data: &[u8],
    range: &std::ops::Range<usize>,
    strings: &[String],
    type_descriptors: &[String],
) -> Result<Vec<ProtoId>, DexError> {
    let mut prototypes = Vec::new();
    for offset in (range.start..range.end).step_by(12) {
        let shorty_index = u32_at(data, offset)?;
        let return_type_index = u32_at(data, offset + 4)?;
        if usize_from_u32(shorty_index)? >= strings.len()
            || usize_from_u32(return_type_index)? >= type_descriptors.len()
        {
            return Err(DexError::InvalidIndex("prototype".to_string()));
        }
        let parameter_types = read_type_list(data, u32_at(data, offset + 8)?, type_descriptors)?;
        prototypes.push(ProtoId {
            return_type_idx: return_type_index,
            parameter_types,
        });
    }
    Ok(prototypes)
}

fn read_method_ids(
    data: &[u8],
    range: std::ops::Range<usize>,
    proto_count: usize,
    strings: &[String],
    type_descriptors: &[String],
) -> Result<Vec<MethodId>, DexError> {
    let count = range.len() / 8;
    let mut methods = Vec::with_capacity(count);
    for index in 0..count {
        let offset = range.start + index * 8;
        let class_idx = u16_at(data, offset)?;
        let proto_idx = u16_at(data, offset + 2)?;
        let name_idx = u32_at(data, offset + 4)?;
        if usize::from(class_idx) >= type_descriptors.len()
            || usize::from(proto_idx) >= proto_count
            || usize_from_u32(name_idx)? >= strings.len()
        {
            return Err(DexError::InvalidIndex("method".to_string()));
        }
        methods.push(MethodId {
            class_idx,
            proto_idx,
            name_idx,
        });
    }
    Ok(methods)
}

fn read_field_ids(
    data: &[u8],
    range: std::ops::Range<usize>,
    strings: &[String],
    type_descriptors: &[String],
) -> Result<Vec<FieldId>, DexError> {
    let count = range.len() / 8;
    let mut fields = Vec::with_capacity(count);
    for index in 0..count {
        let offset = range.start + index * 8;
        let class_idx = u16_at(data, offset)?;
        let type_idx = u16_at(data, offset + 2)?;
        let name_idx = u32_at(data, offset + 4)?;
        if usize::from(class_idx) >= type_descriptors.len()
            || usize::from(type_idx) >= type_descriptors.len()
            || usize_from_u32(name_idx)? >= strings.len()
        {
            return Err(DexError::InvalidIndex("field".to_string()));
        }
        fields.push(FieldId {
            class_idx,
            type_idx,
            name_idx,
        });
    }
    Ok(fields)
}

fn read_classes(
    data: &[u8],
    range: std::ops::Range<usize>,
    fields: &mut [DexFieldReference],
    type_descriptors: &[String],
    method_ids: &[MethodId],
    strings: &[String],
) -> Result<Vec<DexClass>, DexError> {
    let count = range.len() / 32;
    let mut classes = Vec::with_capacity(count);
    for index in 0..count {
        let offset = range.start + index * 32;
        let class_idx = u32_at(data, offset)?;
        let access_flags = u32_at(data, offset + 4)?;
        let superclass_idx = u32_at(data, offset + 8)?;
        let class_data_off = u32_at(data, offset + 24)?;
        let descriptor = type_descriptors
            .get(usize_from_u32(class_idx)?)
            .cloned()
            .ok_or_else(|| DexError::InvalidIndex("class descriptor".to_string()))?;
        let superclass = if superclass_idx == NO_INDEX {
            None
        } else {
            Some(
                type_descriptors
                    .get(usize_from_u32(superclass_idx)?)
                    .cloned()
                    .ok_or_else(|| DexError::InvalidIndex("superclass descriptor".to_string()))?,
            )
        };
        let mut class = DexClass {
            descriptor,
            superclass,
            interfaces: read_type_list(data, u32_at(data, offset + 12)?, type_descriptors)?,
            access_flags,
            methods: Vec::new(),
            fields: Vec::new(),
        };
        if class_data_off != 0 {
            read_class_methods(
                data,
                class_data_off,
                method_ids,
                strings,
                fields,
                type_descriptors,
                &mut class,
            )?
        }
        let values = u32_at(data, offset + 28)?;
        if values != 0 {
            static_values::read(
                data,
                values,
                &class.fields,
                fields,
                strings,
                type_descriptors,
            )?;
        }
        classes.push(class);
    }
    Ok(classes)
}

fn read_class_methods(
    data: &[u8],
    offset: u32,
    method_ids: &[MethodId],
    strings: &[String],
    fields: &mut [DexFieldReference],
    type_descriptors: &[String],
    class: &mut DexClass,
) -> Result<(), DexError> {
    let mut cursor = usize_from_u32(offset)?;
    let static_fields_size = read_uleb128(data, &mut cursor)?;
    let instance_fields_size = read_uleb128(data, &mut cursor)?;
    let direct_methods_size = read_uleb128(data, &mut cursor)?;
    let virtual_methods_size = read_uleb128(data, &mut cursor)?;
    for (is_static, count) in [(true, static_fields_size), (false, instance_fields_size)] {
        let mut index = 0u32;
        for _ in 0..count {
            index = index
                .checked_add(read_uleb128(data, &mut cursor)?)
                .ok_or(DexError::InvalidClassData)?;
            let field = fields
                .get_mut(usize_from_u32(index)?)
                .ok_or(DexError::InvalidClassData)?;
            let flags = read_uleb128(data, &mut cursor)?;
            if field.declaring_class != class.descriptor
                || (flags & 8 != 0) != is_static
                || field.access_flags.replace(flags).is_some()
            {
                return Err(DexError::InvalidClassData);
            }
            class.fields.push(index);
        }
    }

    let mut previous_index = 0u32;
    let method_count = direct_methods_size
        .checked_add(virtual_methods_size)
        .ok_or(DexError::InvalidClassData)?;
    for method_offset in 0..method_count {
        let index_diff = read_uleb128(data, &mut cursor)?;
        let method_index = if method_offset == 0 || method_offset == direct_methods_size {
            index_diff
        } else {
            previous_index
                .checked_add(index_diff)
                .ok_or(DexError::InvalidClassData)?
        };
        previous_index = method_index;
        let access_flags = read_uleb128(data, &mut cursor)?;
        let code_offset = read_uleb128(data, &mut cursor)?;
        let method_id = method_ids
            .get(usize_from_u32(method_index)?)
            .ok_or_else(|| DexError::InvalidIndex("class method".to_string()))?;
        let name = strings
            .get(usize_from_u32(method_id.name_idx)?)
            .cloned()
            .ok_or_else(|| DexError::InvalidIndex("method name".to_string()))?;
        let declaring_class = type_descriptors
            .get(usize::from(method_id.class_idx))
            .cloned()
            .ok_or_else(|| DexError::InvalidIndex("class method owner".to_string()))?;
        if declaring_class != class.descriptor {
            return Err(DexError::InvalidClassData);
        }
        let code = if code_offset == 0 {
            None
        } else {
            Some(read_code_item(data, code_offset)?)
        };
        class.methods.push(DexMethod {
            method_index,
            declaring_class,
            name,
            access_flags,
            code,
        });
    }
    Ok(())
}

fn read_code_item(data: &[u8], offset: u32) -> Result<DexCode, DexError> {
    let offset = usize_from_u32(offset)?;
    if !offset.is_multiple_of(4) {
        return Err(DexError::InvalidCodeItem);
    }
    let header_end = offset.checked_add(16).ok_or(DexError::InvalidCodeItem)?;
    let header = data
        .get(offset..header_end)
        .ok_or(DexError::InvalidCodeItem)?;
    let registers_size = u16::from_le_bytes([header[0], header[1]]);
    let ins_size = u16::from_le_bytes([header[2], header[3]]);
    let outs_size = u16::from_le_bytes([header[4], header[5]]);
    let instructions_size = usize_from_u32(u32::from_le_bytes([
        header[12], header[13], header[14], header[15],
    ]))?;
    let instruction_bytes = instructions_size
        .checked_mul(2)
        .ok_or(DexError::InvalidCodeItem)?;
    let instructions_start = offset.checked_add(16).ok_or(DexError::InvalidCodeItem)?;
    let instructions_end = instructions_start
        .checked_add(instruction_bytes)
        .ok_or(DexError::InvalidCodeItem)?;
    let instructions = data
        .get(instructions_start..instructions_end)
        .ok_or(DexError::InvalidCodeItem)?
        .chunks_exact(2)
        .map(|bytes| u16::from_le_bytes([bytes[0], bytes[1]]))
        .collect();
    Ok(DexCode {
        registers_size,
        ins_size,
        outs_size,
        instructions,
    })
}

fn read_string(data: &[u8], offset: u32) -> Result<String, DexError> {
    let mut cursor = usize_from_u32(offset)?;
    let utf16_length = read_uleb128(data, &mut cursor)? as usize;
    let start = cursor;
    while data.get(cursor).copied().ok_or(DexError::InvalidString)? != 0 {
        cursor = cursor.checked_add(1).ok_or(DexError::InvalidString)?;
    }
    let text = decode_modified_utf8(data.get(start..cursor).ok_or(DexError::InvalidString)?)?;
    if text.encode_utf16().count() != utf16_length {
        return Err(DexError::InvalidString);
    }
    Ok(text)
}

pub(crate) fn decode_modified_utf8(bytes: &[u8]) -> Result<String, DexError> {
    let mut units = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        let first = bytes[index];
        if first & 0x80 == 0 {
            units.push(u16::from(first));
            index += 1;
        } else if first & 0xe0 == 0xc0 {
            let second = *bytes.get(index + 1).ok_or(DexError::InvalidString)?;
            if second & 0xc0 != 0x80 {
                return Err(DexError::InvalidString);
            }
            let value = (u16::from(first & 0x1f) << 6) | u16::from(second & 0x3f);
            units.push(value);
            index += 2;
        } else if first & 0xf0 == 0xe0 {
            let second = *bytes.get(index + 1).ok_or(DexError::InvalidString)?;
            let third = *bytes.get(index + 2).ok_or(DexError::InvalidString)?;
            if second & 0xc0 != 0x80 || third & 0xc0 != 0x80 {
                return Err(DexError::InvalidString);
            }
            let value = (u16::from(first & 0x0f) << 12)
                | (u16::from(second & 0x3f) << 6)
                | u16::from(third & 0x3f);
            units.push(value);
            index += 3;
        } else {
            return Err(DexError::InvalidString);
        }
    }
    String::from_utf16(&units).map_err(|_| DexError::InvalidString)
}

fn read_uleb128(data: &[u8], cursor: &mut usize) -> Result<u32, DexError> {
    let mut value = 0u32;
    for byte_index in 0..5 {
        let byte = *data.get(*cursor).ok_or(DexError::InvalidLeb128)?;
        *cursor = (*cursor).checked_add(1).ok_or(DexError::InvalidLeb128)?;
        let payload = u32::from(byte & 0x7f);
        let shift = byte_index * 7;
        if shift == 28 && payload > 0x0f {
            return Err(DexError::InvalidLeb128);
        }
        value |= payload << shift;
        if byte & 0x80 == 0 {
            return Ok(value);
        }
    }
    Err(DexError::InvalidLeb128)
}

fn checked_range(
    data: &[u8],
    offset: u32,
    count: u32,
    stride: usize,
    label: &str,
) -> Result<std::ops::Range<usize>, DexError> {
    let offset = usize_from_u32(offset)?;
    let count = usize_from_u32(count)?;
    let length = count
        .checked_mul(stride)
        .ok_or_else(|| DexError::OutOfBounds(format!("{label} size overflows")))?;
    let end = offset
        .checked_add(length)
        .ok_or_else(|| DexError::OutOfBounds(format!("{label} offset overflows")))?;
    if offset > data.len() || end > data.len() {
        return Err(DexError::OutOfBounds(label.to_string()));
    }
    Ok(offset..end)
}

fn u16_at(data: &[u8], offset: usize) -> Result<u16, DexError> {
    let end = offset
        .checked_add(2)
        .ok_or_else(|| DexError::OutOfBounds("u16".to_string()))?;
    let bytes = data
        .get(offset..end)
        .ok_or_else(|| DexError::OutOfBounds("u16".to_string()))?;
    Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
}

fn u32_at(data: &[u8], offset: usize) -> Result<u32, DexError> {
    let end = offset
        .checked_add(4)
        .ok_or_else(|| DexError::OutOfBounds("u32".to_string()))?;
    let bytes = data
        .get(offset..end)
        .ok_or_else(|| DexError::OutOfBounds("u32".to_string()))?;
    Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

fn usize_from_u32(value: u32) -> Result<usize, DexError> {
    usize::try_from(value)
        .map_err(|_| DexError::OutOfBounds("value does not fit usize".to_string()))
}
