use std::collections::BTreeMap;
use std::fmt;

const RES_TABLE_TYPE: u16 = 0x0002;
const RES_STRING_POOL_TYPE: u16 = 0x0001;
const RES_TABLE_PACKAGE_TYPE: u16 = 0x0200;
const RES_TABLE_TYPE_TYPE: u16 = 0x0201;
const NO_ENTRY: u32 = 0xffff_ffff;
const UTF8_FLAG: u32 = 0x100;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResourceError {
    TooShort,
    InvalidHeader(String),
    OutOfBounds(String),
    InvalidStringPool(String),
}

impl fmt::Display for ResourceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooShort => write!(formatter, "resource table is shorter than its header"),
            Self::InvalidHeader(detail) => {
                write!(formatter, "resource table header is invalid: {detail}")
            }
            Self::OutOfBounds(detail) => {
                write!(formatter, "resource table data is out of bounds: {detail}")
            }
            Self::InvalidStringPool(detail) => {
                write!(formatter, "resource string pool is invalid: {detail}")
            }
        }
    }
}

impl std::error::Error for ResourceError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourceTable {
    strings: Vec<String>,
    values: BTreeMap<u32, String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeResources {
    pub table: ResourceTable,
    pub layouts: BTreeMap<u32, Vec<u8>>,
}

impl RuntimeResources {
    pub fn resolve_layout(&self, resource_id: u32) -> Option<&[u8]> {
        self.layouts.get(&resource_id).map(Vec::as_slice)
    }
}

impl ResourceTable {
    pub fn empty() -> Self {
        Self {
            strings: Vec::new(),
            values: BTreeMap::new(),
        }
    }

    pub fn parse(data: &[u8]) -> Result<Self, ResourceError> {
        if data.len() < 12 {
            return Err(ResourceError::TooShort);
        }
        if u16_at(data, 0)? != RES_TABLE_TYPE {
            return Err(ResourceError::InvalidHeader(
                "root chunk is not a resource table".to_string(),
            ));
        }
        let header_size = usize::from(u16_at(data, 2)?);
        let total_size = usize_from_u32(u32_at(data, 4)?)?;
        if header_size < 12 || total_size < header_size || total_size > data.len() {
            return Err(ResourceError::InvalidHeader(
                "root chunk size is out of range".to_string(),
            ));
        }

        let mut table = Self {
            strings: Vec::new(),
            values: BTreeMap::new(),
        };
        let mut offset = header_size;
        while offset < total_size {
            let (chunk_type, chunk_header_size, chunk_end) =
                chunk_bounds(data, offset, total_size)?;
            match chunk_type {
                RES_STRING_POOL_TYPE => {
                    table.strings = parse_string_pool(data, offset, chunk_header_size, chunk_end)?;
                }
                RES_TABLE_PACKAGE_TYPE => {
                    parse_package(
                        data,
                        offset,
                        chunk_header_size,
                        chunk_end,
                        &table.strings,
                        &mut table.values,
                    )?;
                }
                _ => {}
            }
            offset = chunk_end;
        }
        Ok(table)
    }

    pub fn string_count(&self) -> usize {
        self.strings.len()
    }

    pub fn resolve_string(&self, resource_id: u32) -> Option<&str> {
        self.values.get(&resource_id).map(String::as_str)
    }

    pub fn file_entries(&self) -> impl Iterator<Item = (u32, &str)> {
        self.values.iter().filter_map(|(resource_id, value)| {
            value
                .starts_with("res/layout/")
                .then_some((*resource_id, value.as_str()))
        })
    }
}

fn parse_package(
    data: &[u8],
    package_offset: usize,
    package_header_size: usize,
    package_end: usize,
    global_strings: &[String],
    values: &mut BTreeMap<u32, String>,
) -> Result<(), ResourceError> {
    if package_header_size < 288 {
        return Err(ResourceError::InvalidHeader(
            "package chunk header is too small".to_string(),
        ));
    }
    let package_id = u32_at(data, package_offset + 8)?;
    let type_id_offset = u32_at(data, package_offset + 284)?;
    let mut offset = package_offset + package_header_size;
    while offset < package_end {
        let (chunk_type, chunk_header_size, chunk_end) = chunk_bounds(data, offset, package_end)?;
        if chunk_type == RES_TABLE_TYPE_TYPE {
            parse_type_chunk(
                data,
                offset,
                chunk_header_size,
                chunk_end,
                ResourceParseContext {
                    package_id,
                    type_id_offset,
                    global_strings,
                    values,
                },
            )?;
        }
        offset = chunk_end;
    }
    Ok(())
}

fn parse_type_chunk(
    data: &[u8],
    offset: usize,
    header_size: usize,
    chunk_end: usize,
    context: ResourceParseContext<'_>,
) -> Result<(), ResourceError> {
    if header_size < 20 {
        return Err(ResourceError::InvalidHeader(
            "resource type header is too small".to_string(),
        ));
    }
    let type_id = u32::from(
        *data
            .get(offset + 8)
            .ok_or_else(|| ResourceError::OutOfBounds("resource type id".to_string()))?,
    ) + context.type_id_offset;
    let entry_count = usize_from_u32(u32_at(data, offset + 12)?)?;
    let entries_start = usize_from_u32(u32_at(data, offset + 16)?)?;
    let offsets_start = offset + header_size;
    let offsets_end =
        offsets_start
            .checked_add(entry_count.checked_mul(4).ok_or_else(|| {
                ResourceError::OutOfBounds("resource entry offset table".to_string())
            })?)
            .ok_or_else(|| ResourceError::OutOfBounds("resource entry offset table".to_string()))?;
    if offsets_end > chunk_end {
        return Err(ResourceError::OutOfBounds(
            "resource entry offset table".to_string(),
        ));
    }
    let entries_base = offset
        .checked_add(entries_start)
        .ok_or_else(|| ResourceError::OutOfBounds("resource entries".to_string()))?;
    for entry_index in 0..entry_count {
        let entry_offset = u32_at(data, offsets_start + entry_index * 4)?;
        if entry_offset == NO_ENTRY {
            continue;
        }
        let entry = entries_base
            .checked_add(usize_from_u32(entry_offset)?)
            .ok_or_else(|| ResourceError::OutOfBounds("resource entry".to_string()))?;
        if entry + 16 > chunk_end {
            return Err(ResourceError::OutOfBounds("resource entry".to_string()));
        }
        let flags = u16_at(data, entry + 2)?;
        if flags & 0x0001 != 0 {
            continue;
        }
        let value_type = *data
            .get(entry + 11)
            .ok_or_else(|| ResourceError::OutOfBounds("resource value type".to_string()))?;
        let value_data = u32_at(data, entry + 12)?;
        if value_type != 0x03 {
            continue;
        }
        let Some(value) = context.global_strings.get(usize_from_u32(value_data)?) else {
            continue;
        };
        let resource_id =
            (context.package_id << 24) | ((type_id & 0xff) << 16) | entry_index as u32;
        context.values.insert(resource_id, value.clone());
    }
    Ok(())
}

struct ResourceParseContext<'a> {
    package_id: u32,
    type_id_offset: u32,
    global_strings: &'a [String],
    values: &'a mut BTreeMap<u32, String>,
}

fn parse_string_pool(
    data: &[u8],
    offset: usize,
    header_size: usize,
    chunk_end: usize,
) -> Result<Vec<String>, ResourceError> {
    if header_size < 28 || offset + header_size > chunk_end {
        return Err(ResourceError::InvalidStringPool(
            "string pool header is too small".to_string(),
        ));
    }
    let string_count = usize_from_u32(u32_at(data, offset + 8)?)?;
    let style_count = usize_from_u32(u32_at(data, offset + 12)?)?;
    let flags = u32_at(data, offset + 16)?;
    let strings_start = usize_from_u32(u32_at(data, offset + 20)?)?;
    let offsets_size = string_count
        .checked_mul(4)
        .and_then(|value| value.checked_add(style_count.checked_mul(4)?))
        .ok_or_else(|| ResourceError::OutOfBounds("string pool offset table".to_string()))?;
    let offsets_start = offset + header_size;
    let offsets_end = offsets_start
        .checked_add(offsets_size)
        .ok_or_else(|| ResourceError::OutOfBounds("string pool offset table".to_string()))?;
    if offsets_end > chunk_end {
        return Err(ResourceError::OutOfBounds(
            "string pool offset table".to_string(),
        ));
    }
    let string_data_start = offset
        .checked_add(strings_start)
        .ok_or_else(|| ResourceError::OutOfBounds("string pool data".to_string()))?;
    let utf8 = flags & UTF8_FLAG != 0;
    let mut strings = Vec::with_capacity(string_count);
    for index in 0..string_count {
        let relative = usize_from_u32(u32_at(data, offsets_start + index * 4)?)?;
        let string_offset = string_data_start
            .checked_add(relative)
            .ok_or_else(|| ResourceError::OutOfBounds("string pool entry".to_string()))?;
        strings.push(read_pool_string(data, string_offset, chunk_end, utf8)?);
    }
    Ok(strings)
}

fn read_pool_string(
    data: &[u8],
    offset: usize,
    chunk_end: usize,
    utf8: bool,
) -> Result<String, ResourceError> {
    if utf8 {
        let (_, after_character_length) = read_utf8_length(data, offset, chunk_end)?;
        let (byte_length, start) = read_utf8_length(data, after_character_length, chunk_end)?;
        let end = start
            .checked_add(byte_length)
            .ok_or_else(|| ResourceError::OutOfBounds("UTF-8 string".to_string()))?;
        let bytes = data
            .get(start..end)
            .ok_or_else(|| ResourceError::OutOfBounds("UTF-8 string".to_string()))?;
        return String::from_utf8(bytes.to_vec())
            .map_err(|_| ResourceError::InvalidStringPool("invalid UTF-8".to_string()));
    }
    let (unit_length, start) = read_utf16_length(data, offset, chunk_end)?;
    let byte_length = unit_length
        .checked_mul(2)
        .ok_or_else(|| ResourceError::OutOfBounds("UTF-16 string".to_string()))?;
    let end = start
        .checked_add(byte_length)
        .ok_or_else(|| ResourceError::OutOfBounds("UTF-16 string".to_string()))?;
    let bytes = data
        .get(start..end)
        .ok_or_else(|| ResourceError::OutOfBounds("UTF-16 string".to_string()))?;
    let units = bytes
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect::<Vec<_>>();
    String::from_utf16(&units)
        .map_err(|_| ResourceError::InvalidStringPool("invalid UTF-16".to_string()))
}

fn read_utf8_length(
    data: &[u8],
    offset: usize,
    chunk_end: usize,
) -> Result<(usize, usize), ResourceError> {
    let first = *data
        .get(offset)
        .filter(|_| offset < chunk_end)
        .ok_or_else(|| ResourceError::OutOfBounds("UTF-8 string length".to_string()))?;
    if first & 0x80 != 0 {
        let second = *data
            .get(offset + 1)
            .ok_or_else(|| ResourceError::OutOfBounds("UTF-8 string length".to_string()))?;
        Ok((
            (usize::from(first & 0x7f) << 8) | usize::from(second),
            offset + 2,
        ))
    } else {
        Ok((usize::from(first), offset + 1))
    }
}

fn read_utf16_length(
    data: &[u8],
    offset: usize,
    chunk_end: usize,
) -> Result<(usize, usize), ResourceError> {
    if offset + 2 > chunk_end {
        return Err(ResourceError::OutOfBounds(
            "UTF-16 string length".to_string(),
        ));
    }
    let first = u16_at(data, offset)?;
    if first & 0x8000 != 0 {
        let second = u16_at(data, offset + 2)?;
        Ok((
            (usize::from(first & 0x7fff) << 16) | usize::from(second),
            offset + 4,
        ))
    } else {
        Ok((usize::from(first), offset + 2))
    }
}

fn chunk_bounds(
    data: &[u8],
    offset: usize,
    limit: usize,
) -> Result<(u16, usize, usize), ResourceError> {
    if offset + 8 > limit {
        return Err(ResourceError::OutOfBounds("chunk header".to_string()));
    }
    let chunk_type = u16_at(data, offset)?;
    let header_size = usize::from(u16_at(data, offset + 2)?);
    let size = usize_from_u32(u32_at(data, offset + 4)?)?;
    if header_size < 8 || size < header_size {
        return Err(ResourceError::InvalidHeader("chunk size".to_string()));
    }
    let end = offset
        .checked_add(size)
        .ok_or_else(|| ResourceError::OutOfBounds("chunk size".to_string()))?;
    if end > limit || end > data.len() {
        return Err(ResourceError::OutOfBounds("chunk boundary".to_string()));
    }
    Ok((chunk_type, header_size, end))
}

fn u16_at(data: &[u8], offset: usize) -> Result<u16, ResourceError> {
    let bytes = data
        .get(offset..offset + 2)
        .ok_or_else(|| ResourceError::OutOfBounds("u16".to_string()))?;
    Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
}

fn u32_at(data: &[u8], offset: usize) -> Result<u32, ResourceError> {
    let bytes = data
        .get(offset..offset + 4)
        .ok_or_else(|| ResourceError::OutOfBounds(format!("u32 at 0x{offset:x}")))?;
    Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

fn usize_from_u32(value: u32) -> Result<usize, ResourceError> {
    usize::try_from(value)
        .map_err(|_| ResourceError::OutOfBounds("value does not fit usize".to_string()))
}
