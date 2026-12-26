//! Minimal reader for Android's compiled binary XML format.
//!
//! The parser only extracts start elements and their attributes. It validates
//! every chunk boundary and never trusts size fields from the input.

const RES_STRING_POOL_TYPE: u16 = 0x0001;
const RES_XML_TYPE: u16 = 0x0003;
const RES_XML_START_ELEMENT_TYPE: u16 = 0x0102;
const RES_XML_END_ELEMENT_TYPE: u16 = 0x0103;
const RES_XML_RESOURCE_MAP_TYPE: u16 = 0x0180;

const UTF8_FLAG: u32 = 0x100;
const NO_INDEX: u32 = 0xffff_ffff;

const TYPE_NULL: u8 = 0x00;
const TYPE_REFERENCE: u8 = 0x01;
const TYPE_STRING: u8 = 0x03;
const TYPE_INT_DEC: u8 = 0x10;
const TYPE_INT_HEX: u8 = 0x11;
const TYPE_INT_BOOLEAN: u8 = 0x12;
const TYPE_DIMENSION: u8 = 0x05;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AttributeValue {
    String(String),
    Integer(i64),
    Boolean(bool),
    Reference(u32),
    Dimension(u32),
    Other(u32),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct XmlAttribute {
    pub name: Option<String>,
    pub resource_id: Option<u32>,
    pub value: AttributeValue,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct XmlElement {
    pub name: String,
    pub attributes: Vec<XmlAttribute>,
    pub depth: usize,
}

pub(crate) fn parse_elements(data: &[u8]) -> Result<Vec<XmlElement>, String> {
    if data.len() < 8 {
        return Err("binary XML is too short".to_string());
    }

    let root_type = u16_at(data, 0)?;
    let root_header_size = usize::from(u16_at(data, 2)?);
    let root_size = usize_from_u32(u32_at(data, 4)?)?;
    if root_type != RES_XML_TYPE {
        return Err(format!("unexpected binary XML root type 0x{root_type:04x}"));
    }
    if root_header_size < 8 {
        return Err("binary XML header size is smaller than the chunk header".to_string());
    }
    if root_size < root_header_size || root_size > data.len() {
        return Err("binary XML document size is out of range".to_string());
    }

    let mut strings: Option<StringPool<'_>> = None;
    let mut resource_ids: Vec<u32> = Vec::new();
    let mut elements = Vec::new();
    let mut element_stack: Vec<String> = Vec::new();
    let mut offset = root_header_size;

    while offset < root_size {
        if root_size - offset < 8 {
            return Err("truncated chunk header in binary XML".to_string());
        }
        let chunk_type = u16_at(data, offset)?;
        let header_size = usize::from(u16_at(data, offset + 2)?);
        let chunk_size = usize_from_u32(u32_at(data, offset + 4)?)?;
        if header_size < 8 || chunk_size < header_size {
            return Err("invalid chunk size in binary XML".to_string());
        }
        let chunk_end = offset
            .checked_add(chunk_size)
            .filter(|chunk_end| *chunk_end <= root_size)
            .ok_or_else(|| "chunk extends past the binary XML document".to_string())?;
        let chunk = &data[offset..chunk_end];

        match chunk_type {
            RES_STRING_POOL_TYPE => {
                strings = Some(StringPool::parse(chunk)?);
            }
            RES_XML_RESOURCE_MAP_TYPE => {
                let body = chunk
                    .get(header_size..)
                    .ok_or_else(|| "resource map header exceeds its chunk".to_string())?;
                if body.len() % 4 != 0 {
                    return Err("resource map size is not a multiple of four".to_string());
                }
                resource_ids = body
                    .chunks_exact(4)
                    .map(|bytes| u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
                    .collect();
            }
            RES_XML_START_ELEMENT_TYPE => {
                let pool = strings
                    .as_ref()
                    .ok_or_else(|| "element appears before the string pool".to_string())?;
                let mut element = parse_start_element(chunk, header_size, pool, &resource_ids)?;
                element.depth = element_stack.len();
                element_stack.push(element.name.clone());
                elements.push(element);
            }
            RES_XML_END_ELEMENT_TYPE => {
                let pool = strings
                    .as_ref()
                    .ok_or_else(|| "element appears before the string pool".to_string())?;
                let name = parse_end_element(chunk, header_size, pool)?;
                let expected_name = element_stack
                    .pop()
                    .ok_or_else(|| "end element has no matching start element".to_string())?;
                if expected_name != name {
                    return Err("end element does not match its start element".to_string());
                }
            }
            _ => {}
        }

        offset = chunk_end;
    }

    if !element_stack.is_empty() {
        return Err("binary XML has an unclosed element".to_string());
    }

    Ok(elements)
}

fn parse_start_element(
    chunk: &[u8],
    header_size: usize,
    pool: &StringPool<'_>,
    resource_ids: &[u32],
) -> Result<XmlElement, String> {
    if header_size < 16 {
        return Err("start element header is too small".to_string());
    }
    let attribute_ext_offset = header_size;
    let attribute_ext = slice(chunk, attribute_ext_offset, 20)?;
    let name_index = u32_at(attribute_ext, 4)?;
    let attribute_start = usize::from(u16_at(attribute_ext, 8)?);
    let attribute_size = usize::from(u16_at(attribute_ext, 10)?);
    let attribute_count = usize::from(u16_at(attribute_ext, 12)?);
    if attribute_start < 20 || attribute_size < 20 {
        return Err("invalid attribute layout in start element".to_string());
    }

    let name = pool
        .get(name_index)?
        .filter(|name| !name.is_empty())
        .ok_or_else(|| "element name is empty".to_string())?;
    let attributes_offset = attribute_ext_offset
        .checked_add(attribute_start)
        .ok_or_else(|| "attribute offset overflows".to_string())?;
    let attributes_size = attribute_size
        .checked_mul(attribute_count)
        .ok_or_else(|| "attribute table size overflows".to_string())?;
    let attributes_end = attributes_offset
        .checked_add(attributes_size)
        .ok_or_else(|| "attribute table offset overflows".to_string())?;
    if attributes_end > chunk.len() {
        return Err("attributes extend past the start element chunk".to_string());
    }

    let mut attributes = Vec::with_capacity(attribute_count);
    for index in 0..attribute_count {
        let base = attributes_offset + index * attribute_size;
        let attribute_name_index = u32_at(chunk, base + 4)?;
        let raw_value_index = u32_at(chunk, base + 8)?;
        let value_size = u16_at(chunk, base + 12)?;
        let data_type = byte_at(chunk, base + 15)?;
        let data = u32_at(chunk, base + 16)?;
        if value_size < 8 {
            return Err("typed attribute value is smaller than eight bytes".to_string());
        }

        let name = pool
            .get(attribute_name_index)?
            .filter(|name| !name.is_empty());
        let resource_id = resource_ids
            .get(usize_from_u32(attribute_name_index).unwrap_or(usize::MAX))
            .copied()
            .filter(|resource_id| *resource_id != 0);
        let value = match data_type {
            TYPE_STRING => AttributeValue::String(pool.get_required(data)?),
            TYPE_INT_DEC => AttributeValue::Integer(i64::from(data as i32)),
            TYPE_INT_HEX => AttributeValue::Integer(i64::from(data)),
            TYPE_INT_BOOLEAN => AttributeValue::Boolean(data != 0),
            TYPE_DIMENSION => AttributeValue::Dimension(data),
            TYPE_REFERENCE => AttributeValue::Reference(data),
            TYPE_NULL => match pool.get(raw_value_index)? {
                Some(raw_value) if !raw_value.is_empty() => AttributeValue::String(raw_value),
                _ => AttributeValue::Other(data),
            },
            _ => AttributeValue::Other(data),
        };
        attributes.push(XmlAttribute {
            name,
            resource_id,
            value,
        });
    }

    Ok(XmlElement {
        name,
        attributes,
        depth: 0,
    })
}

fn parse_end_element(
    chunk: &[u8],
    header_size: usize,
    pool: &StringPool<'_>,
) -> Result<String, String> {
    if header_size < 16 {
        return Err("end element header is too small".to_string());
    }
    let name_index = u32_at(chunk, header_size + 4)?;
    pool.get(name_index)?
        .filter(|name| !name.is_empty())
        .ok_or_else(|| "end element name is empty".to_string())
}

struct StringPool<'a> {
    chunk: &'a [u8],
    offsets: Vec<usize>,
    utf8: bool,
}

impl<'a> StringPool<'a> {
    fn parse(chunk: &'a [u8]) -> Result<Self, String> {
        let header_size = usize::from(u16_at(chunk, 2)?);
        if header_size < 28 {
            return Err("string pool header is too small".to_string());
        }
        let string_count = usize_from_u32(u32_at(chunk, 8)?)?;
        let style_count = usize_from_u32(u32_at(chunk, 12)?)?;
        let flags = u32_at(chunk, 16)?;
        let strings_start = usize_from_u32(u32_at(chunk, 20)?)?;

        let string_offsets_size = string_count
            .checked_mul(4)
            .ok_or_else(|| "string offset table overflows".to_string())?;
        let style_offsets_size = style_count
            .checked_mul(4)
            .ok_or_else(|| "style offset table overflows".to_string())?;
        let offsets_end = header_size
            .checked_add(string_offsets_size)
            .and_then(|end| end.checked_add(style_offsets_size))
            .ok_or_else(|| "string pool offset table overflows".to_string())?;
        if offsets_end > chunk.len() {
            return Err("string pool offset table exceeds its chunk".to_string());
        }
        if string_count > 0 && (strings_start < offsets_end || strings_start > chunk.len()) {
            return Err("invalid string data start in string pool".to_string());
        }

        let mut offsets = Vec::with_capacity(string_count);
        for index in 0..string_count {
            let raw_offset = usize_from_u32(u32_at(chunk, header_size + index * 4)?)?;
            let absolute = strings_start
                .checked_add(raw_offset)
                .ok_or_else(|| "string offset overflows".to_string())?;
            if absolute > chunk.len() {
                return Err("string offset exceeds the string pool".to_string());
            }
            offsets.push(absolute);
        }

        Ok(Self {
            chunk,
            offsets,
            utf8: flags & UTF8_FLAG != 0,
        })
    }

    fn get(&self, index: u32) -> Result<Option<String>, String> {
        if index == NO_INDEX {
            return Ok(None);
        }
        let index = usize_from_u32(index)?;
        let offset = *self
            .offsets
            .get(index)
            .ok_or_else(|| format!("string index {index} is out of range"))?;
        self.read(offset).map(Some)
    }

    fn get_required(&self, index: u32) -> Result<String, String> {
        self.get(index)?
            .ok_or_else(|| "required string value is missing".to_string())
    }

    fn read(&self, offset: usize) -> Result<String, String> {
        if self.utf8 {
            let (_, after_character_length) = decode_utf8_length(self.chunk, offset)?;
            let (byte_length, data_start) = decode_utf8_length(self.chunk, after_character_length)?;
            let bytes = slice(self.chunk, data_start, byte_length)?;
            std::str::from_utf8(bytes)
                .map(str::to_string)
                .map_err(|_| "string pool contains invalid UTF-8".to_string())
        } else {
            let (unit_length, data_start) = decode_utf16_length(self.chunk, offset)?;
            let byte_length = unit_length
                .checked_mul(2)
                .ok_or_else(|| "UTF-16 string length overflows".to_string())?;
            let bytes = slice(self.chunk, data_start, byte_length)?;
            let units: Vec<u16> = bytes
                .chunks_exact(2)
                .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                .collect();
            String::from_utf16(&units)
                .map_err(|_| "string pool contains invalid UTF-16".to_string())
        }
    }
}

fn decode_utf8_length(data: &[u8], offset: usize) -> Result<(usize, usize), String> {
    let first = byte_at(data, offset)?;
    if first & 0x80 != 0 {
        let second = byte_at(data, offset + 1)?;
        let length = (usize::from(first & 0x7f) << 8) | usize::from(second);
        Ok((length, offset + 2))
    } else {
        Ok((usize::from(first), offset + 1))
    }
}

fn decode_utf16_length(data: &[u8], offset: usize) -> Result<(usize, usize), String> {
    let first = u16_at(data, offset)?;
    if first & 0x8000 != 0 {
        let second = u16_at(data, offset + 2)?;
        let length = (usize::from(first & 0x7fff) << 16) | usize::from(second);
        Ok((length, offset + 4))
    } else {
        Ok((usize::from(first), offset + 2))
    }
}

fn slice(data: &[u8], offset: usize, length: usize) -> Result<&[u8], String> {
    let end = offset
        .checked_add(length)
        .ok_or_else(|| "offset overflow while reading binary XML".to_string())?;
    data.get(offset..end)
        .ok_or_else(|| "unexpected end of binary XML".to_string())
}

fn byte_at(data: &[u8], offset: usize) -> Result<u8, String> {
    data.get(offset)
        .copied()
        .ok_or_else(|| "unexpected end of binary XML".to_string())
}

fn u16_at(data: &[u8], offset: usize) -> Result<u16, String> {
    let bytes = slice(data, offset, 2)?;
    Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
}

fn u32_at(data: &[u8], offset: usize) -> Result<u32, String> {
    let bytes = slice(data, offset, 4)?;
    Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

fn usize_from_u32(value: u32) -> Result<usize, String> {
    usize::try_from(value).map_err(|_| "value does not fit in memory address space".to_string())
}
