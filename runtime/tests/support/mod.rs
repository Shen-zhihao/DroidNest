#![allow(dead_code)]

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

pub const ATTR_NAME: u32 = 0x0101_0003;
pub const ATTR_VERSION_CODE: u32 = 0x0101_021b;
pub const ATTR_VERSION_NAME: u32 = 0x0101_021c;

const ANDROID_NAMESPACE: &str = "http://schemas.android.com/apk/res/android";
const NO_INDEX: u32 = 0xffff_ffff;

const RES_STRING_POOL_TYPE: u16 = 0x0001;
const RES_XML_TYPE: u16 = 0x0003;
const RES_XML_START_ELEMENT_TYPE: u16 = 0x0102;
const RES_XML_END_ELEMENT_TYPE: u16 = 0x0103;
const RES_XML_RESOURCE_MAP_TYPE: u16 = 0x0180;

const TYPE_STRING: u8 = 0x03;
const TYPE_REFERENCE: u8 = 0x01;
const TYPE_INT_DEC: u8 = 0x10;
const TYPE_DIMENSION: u8 = 0x05;

static TEMP_DIR_COUNTER: AtomicUsize = AtomicUsize::new(0);

pub struct TempDir {
    path: PathBuf,
}

impl TempDir {
    pub fn new() -> Self {
        let sequence = TEMP_DIR_COUNTER.fetch_add(1, Ordering::Relaxed);
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock is after unix epoch")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "droidnest-runtime-test-{}-{timestamp}-{sequence}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create temp directory");
        Self { path }
    }

    pub fn join(&self, name: &str) -> PathBuf {
        self.path.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[derive(Debug, Clone)]
pub enum AttrValue {
    String(String),
    Int(i32),
    Reference(u32),
    Dimension(u32),
}

#[derive(Debug, Clone)]
pub struct Attr {
    pub name: String,
    pub resource_id: Option<u32>,
    pub value: AttrValue,
    pub hide_name: bool,
    pub android_namespace: bool,
}

impl Attr {
    pub fn plain_string(name: &str, value: &str) -> Self {
        Self {
            name: name.to_string(),
            resource_id: None,
            value: AttrValue::String(value.to_string()),
            hide_name: false,
            android_namespace: false,
        }
    }

    pub fn android_string(name: &str, resource_id: u32, value: &str) -> Self {
        Self {
            name: name.to_string(),
            resource_id: Some(resource_id),
            value: AttrValue::String(value.to_string()),
            hide_name: false,
            android_namespace: true,
        }
    }

    pub fn android_int(name: &str, resource_id: u32, value: i32) -> Self {
        Self {
            name: name.to_string(),
            resource_id: Some(resource_id),
            value: AttrValue::Int(value),
            hide_name: false,
            android_namespace: true,
        }
    }

    pub fn android_reference(name: &str, resource_id: u32, reference: u32) -> Self {
        Self {
            name: name.to_string(),
            resource_id: Some(resource_id),
            value: AttrValue::Reference(reference),
            hide_name: false,
            android_namespace: true,
        }
    }

    pub fn android_dimension(name: &str, resource_id: u32, value: u32) -> Self {
        Self {
            name: name.to_string(),
            resource_id: Some(resource_id),
            value: AttrValue::Dimension(value),
            hide_name: false,
            android_namespace: true,
        }
    }

    pub fn hidden_android_int(resource_id: u32, value: i32) -> Self {
        Self {
            name: String::new(),
            resource_id: Some(resource_id),
            value: AttrValue::Int(value),
            hide_name: true,
            android_namespace: true,
        }
    }

    pub fn hidden_android_string(resource_id: u32, value: &str) -> Self {
        Self {
            name: String::new(),
            resource_id: Some(resource_id),
            value: AttrValue::String(value.to_string()),
            hide_name: true,
            android_namespace: true,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Element {
    pub name: String,
    pub attrs: Vec<Attr>,
    pub depth: usize,
}

impl Element {
    pub fn new(name: &str, attrs: Vec<Attr>) -> Self {
        Self {
            name: name.to_string(),
            attrs,
            depth: 0,
        }
    }

    pub fn at_depth(name: &str, attrs: Vec<Attr>, depth: usize) -> Self {
        Self {
            name: name.to_string(),
            attrs,
            depth,
        }
    }
}

pub fn manifest_element(
    package: &str,
    version_code: Option<i32>,
    version_name: Option<&str>,
) -> Element {
    let mut attrs = vec![Attr::plain_string("package", package)];
    if let Some(version_code) = version_code {
        attrs.push(Attr::android_int(
            "versionCode",
            ATTR_VERSION_CODE,
            version_code,
        ));
    }
    if let Some(version_name) = version_name {
        attrs.push(Attr::android_string(
            "versionName",
            ATTR_VERSION_NAME,
            version_name,
        ));
    }
    Element::new("manifest", attrs)
}

pub fn permission_element(element_name: &str, permission: &str) -> Element {
    Element::new(
        element_name,
        vec![Attr::android_string("name", ATTR_NAME, permission)],
    )
}

pub fn application_element() -> Element {
    Element::new("application", Vec::new())
}

struct StringPool {
    strings: Vec<String>,
    resource_ids: Vec<u32>,
    utf8: bool,
    android_namespace: Option<u32>,
}

impl StringPool {
    fn new(utf8: bool) -> Self {
        Self {
            strings: Vec::new(),
            resource_ids: Vec::new(),
            utf8,
            android_namespace: None,
        }
    }

    fn intern(&mut self, value: &str) -> u32 {
        if let Some(index) = self.strings.iter().position(|existing| existing == value) {
            return index as u32;
        }
        self.push_string(value)
    }

    fn push_string(&mut self, value: &str) -> u32 {
        let index = self.strings.len();
        self.strings.push(value.to_string());
        self.resource_ids.resize(index + 1, 0);
        index as u32
    }

    fn intern_attribute_name(&mut self, attr: &Attr) -> u32 {
        if attr.hide_name || attr.name.is_empty() {
            let index = self.push_string("");
            let resource_id = attr.resource_id.unwrap_or(0);
            self.resource_ids[index as usize] = resource_id;
            return index;
        }
        let index = self.intern(&attr.name);
        if let Some(resource_id) = attr.resource_id {
            self.resource_ids[index as usize] = resource_id;
        }
        index
    }

    fn android_namespace_index(&mut self) -> u32 {
        if let Some(index) = self.android_namespace {
            return index;
        }
        let index = self.intern(ANDROID_NAMESPACE);
        self.android_namespace = Some(index);
        index
    }

    fn build_chunk(&self) -> Vec<u8> {
        let mut string_data = Vec::new();
        let mut offsets = Vec::with_capacity(self.strings.len());

        for value in &self.strings {
            offsets.push(string_data.len() as u32);
            if self.utf8 {
                let utf16_len = value.encode_utf16().count();
                encode_utf8_length(&mut string_data, utf16_len);
                encode_utf8_length(&mut string_data, value.len());
                string_data.extend_from_slice(value.as_bytes());
                string_data.push(0);
            } else {
                let units: Vec<u16> = value.encode_utf16().collect();
                encode_utf16_length(&mut string_data, units.len());
                for unit in units {
                    string_data.extend_from_slice(&unit.to_le_bytes());
                }
                string_data.extend_from_slice(&0u16.to_le_bytes());
            }
        }

        let header_size = 28usize;
        let strings_start = header_size + offsets.len() * 4;
        let raw_size = strings_start + string_data.len();
        let chunk_size = raw_size.div_ceil(4) * 4;
        let mut chunk = Vec::with_capacity(chunk_size);
        chunk.extend_from_slice(&RES_STRING_POOL_TYPE.to_le_bytes());
        chunk.extend_from_slice(&(header_size as u16).to_le_bytes());
        chunk.extend_from_slice(&(chunk_size as u32).to_le_bytes());
        chunk.extend_from_slice(&(self.strings.len() as u32).to_le_bytes());
        chunk.extend_from_slice(&0u32.to_le_bytes());
        chunk.extend_from_slice(&(if self.utf8 { 0x100u32 } else { 0u32 }).to_le_bytes());
        chunk.extend_from_slice(&(strings_start as u32).to_le_bytes());
        chunk.extend_from_slice(&0u32.to_le_bytes());
        for offset in offsets {
            chunk.extend_from_slice(&offset.to_le_bytes());
        }
        chunk.extend_from_slice(&string_data);
        chunk.resize(chunk_size, 0);
        chunk
    }

    fn build_resource_map(&self) -> Option<Vec<u8>> {
        let last_index = self.resource_ids.iter().rposition(|&id| id != 0)?;
        let ids = &self.resource_ids[..=last_index];
        let chunk_size = 8 + ids.len() * 4;
        let mut chunk = Vec::with_capacity(chunk_size);
        chunk.extend_from_slice(&RES_XML_RESOURCE_MAP_TYPE.to_le_bytes());
        chunk.extend_from_slice(&8u16.to_le_bytes());
        chunk.extend_from_slice(&(chunk_size as u32).to_le_bytes());
        for id in ids {
            chunk.extend_from_slice(&id.to_le_bytes());
        }
        Some(chunk)
    }
}

fn encode_utf8_length(output: &mut Vec<u8>, length: usize) {
    if length > 0x7f {
        output.push(0x80 | ((length >> 8) & 0x7f) as u8);
        output.push((length & 0xff) as u8);
    } else {
        output.push(length as u8);
    }
}

fn encode_utf16_length(output: &mut Vec<u8>, length: usize) {
    if length > 0x7fff {
        let first = 0x8000 | ((length >> 16) as u16 & 0x7fff);
        output.extend_from_slice(&first.to_le_bytes());
        output.extend_from_slice(&(length as u16).to_le_bytes());
    } else {
        output.extend_from_slice(&(length as u16).to_le_bytes());
    }
}

struct PreparedAttr {
    namespace: u32,
    name: u32,
    raw_value: u32,
    data_type: u8,
    data: u32,
}

struct PreparedElement {
    name: u32,
    attrs: Vec<PreparedAttr>,
    depth: usize,
}

pub fn build_axml(elements: &[Element], utf8: bool) -> Vec<u8> {
    let mut pool = StringPool::new(utf8);
    let has_android_attrs = elements
        .iter()
        .flat_map(|element| &element.attrs)
        .any(|attr| attr.android_namespace);
    let android_namespace = if has_android_attrs {
        Some(pool.android_namespace_index())
    } else {
        None
    };

    let mut prepared = Vec::with_capacity(elements.len());
    for element in elements {
        let name = pool.intern(&element.name);
        let mut attrs = Vec::with_capacity(element.attrs.len());
        for attr in &element.attrs {
            let attr_name = pool.intern_attribute_name(attr);
            let namespace = if attr.android_namespace {
                android_namespace.unwrap_or(NO_INDEX)
            } else {
                NO_INDEX
            };
            let (raw_value, data_type, data) = match &attr.value {
                AttrValue::String(value) => {
                    let index = pool.intern(value);
                    (index, TYPE_STRING, index)
                }
                AttrValue::Int(value) => (NO_INDEX, TYPE_INT_DEC, *value as u32),
                AttrValue::Reference(reference) => (NO_INDEX, TYPE_REFERENCE, *reference),
                AttrValue::Dimension(value) => (NO_INDEX, TYPE_DIMENSION, *value),
            };
            attrs.push(PreparedAttr {
                namespace,
                name: attr_name,
                raw_value,
                data_type,
                data,
            });
        }
        prepared.push(PreparedElement {
            name,
            attrs,
            depth: element.depth,
        });
    }

    let mut body = pool.build_chunk();
    if let Some(resource_map) = pool.build_resource_map() {
        body.extend_from_slice(&resource_map);
    }

    let mut open_elements = Vec::new();
    for element in &prepared {
        while open_elements.len() > element.depth {
            append_end_element(&mut body, open_elements.pop().expect("open element"));
        }
        assert_eq!(open_elements.len(), element.depth);
        let chunk_size = 16 + 20 + 20 * element.attrs.len();
        body.extend_from_slice(&RES_XML_START_ELEMENT_TYPE.to_le_bytes());
        body.extend_from_slice(&16u16.to_le_bytes());
        body.extend_from_slice(&(chunk_size as u32).to_le_bytes());
        body.extend_from_slice(&1u32.to_le_bytes());
        body.extend_from_slice(&NO_INDEX.to_le_bytes());
        body.extend_from_slice(&NO_INDEX.to_le_bytes());
        body.extend_from_slice(&element.name.to_le_bytes());
        body.extend_from_slice(&20u16.to_le_bytes());
        body.extend_from_slice(&20u16.to_le_bytes());
        body.extend_from_slice(&(element.attrs.len() as u16).to_le_bytes());
        body.extend_from_slice(&0u16.to_le_bytes());
        body.extend_from_slice(&0u16.to_le_bytes());
        body.extend_from_slice(&0u16.to_le_bytes());
        for attr in &element.attrs {
            body.extend_from_slice(&attr.namespace.to_le_bytes());
            body.extend_from_slice(&attr.name.to_le_bytes());
            body.extend_from_slice(&attr.raw_value.to_le_bytes());
            body.extend_from_slice(&8u16.to_le_bytes());
            body.push(0);
            body.push(attr.data_type);
            body.extend_from_slice(&attr.data.to_le_bytes());
        }
        open_elements.push(element.name);
    }
    while let Some(name) = open_elements.pop() {
        append_end_element(&mut body, name);
    }

    let total_size = 8 + body.len();
    let mut axml = Vec::with_capacity(total_size);
    axml.extend_from_slice(&RES_XML_TYPE.to_le_bytes());
    axml.extend_from_slice(&8u16.to_le_bytes());
    axml.extend_from_slice(&(total_size as u32).to_le_bytes());
    axml.extend_from_slice(&body);
    axml
}

fn append_end_element(output: &mut Vec<u8>, name: u32) {
    output.extend_from_slice(&RES_XML_END_ELEMENT_TYPE.to_le_bytes());
    output.extend_from_slice(&16u16.to_le_bytes());
    output.extend_from_slice(&24u32.to_le_bytes());
    output.extend_from_slice(&1u32.to_le_bytes());
    output.extend_from_slice(&NO_INDEX.to_le_bytes());
    output.extend_from_slice(&NO_INDEX.to_le_bytes());
    output.extend_from_slice(&name.to_le_bytes());
}

pub fn build_minimal_dex(class_name: &str, superclass_name: &str) -> Vec<u8> {
    let strings = vec![
        "V".to_string(),
        class_name.to_string(),
        superclass_name.to_string(),
        "<init>".to_string(),
        "onCreate".to_string(),
    ];
    let class_name_index = 1u32;
    let superclass_name_index = 2u32;
    let void_name_index = 0u32;
    let mut dex = vec![0u8; 0x70];
    let string_ids_off = dex.len();
    dex.resize(dex.len() + strings.len() * 4, 0);
    align_vec(&mut dex, 4);
    let type_ids_off = dex.len();
    for index in [class_name_index, superclass_name_index, void_name_index] {
        append_u32(&mut dex, index);
    }
    align_vec(&mut dex, 4);
    let proto_ids_off = dex.len();
    append_u32(&mut dex, void_name_index);
    append_u32(&mut dex, 2);
    append_u32(&mut dex, 0);
    align_vec(&mut dex, 4);
    let method_ids_off = dex.len();
    append_u16(&mut dex, 0);
    append_u16(&mut dex, 0);
    append_u32(&mut dex, 3);
    append_u16(&mut dex, 0);
    append_u16(&mut dex, 0);
    append_u32(&mut dex, 4);
    align_vec(&mut dex, 4);
    let class_defs_off = dex.len();
    dex.resize(dex.len() + 32, 0);
    align_vec(&mut dex, 4);
    let data_off = dex.len();

    let mut string_offsets = Vec::with_capacity(strings.len());
    for string in &strings {
        string_offsets.push((dex.len() - data_off) as u32);
        append_uleb128(&mut dex, string.encode_utf16().count() as u32);
        dex.extend_from_slice(string.as_bytes());
        dex.push(0);
    }
    align_vec(&mut dex, 4);
    let direct_code_off = dex.len() as u32;
    append_return_void_code(&mut dex);
    align_vec(&mut dex, 4);
    let virtual_code_off = dex.len() as u32;
    append_return_void_code(&mut dex);
    align_vec(&mut dex, 4);
    let class_data_off = dex.len() as u32;
    append_uleb128(&mut dex, 0);
    append_uleb128(&mut dex, 0);
    append_uleb128(&mut dex, 1);
    append_uleb128(&mut dex, 1);
    append_uleb128(&mut dex, 0);
    append_uleb128(&mut dex, 1);
    append_uleb128(&mut dex, direct_code_off);
    append_uleb128(&mut dex, 1);
    append_uleb128(&mut dex, 1);
    append_uleb128(&mut dex, virtual_code_off);

    let file_size = dex.len() as u32;
    let data_size = file_size - data_off as u32;
    write_u32_at(&mut dex, 0x20, file_size);
    write_u32_at(&mut dex, 0x24, 0x70);
    write_u32_at(&mut dex, 0x28, 0x1234_5678);
    write_u32_at(&mut dex, 0x38, strings.len() as u32);
    write_u32_at(&mut dex, 0x3c, string_ids_off as u32);
    write_u32_at(&mut dex, 0x40, 3);
    write_u32_at(&mut dex, 0x44, type_ids_off as u32);
    write_u32_at(&mut dex, 0x48, 1);
    write_u32_at(&mut dex, 0x4c, proto_ids_off as u32);
    write_u32_at(&mut dex, 0x50, 0);
    write_u32_at(&mut dex, 0x54, 0);
    write_u32_at(&mut dex, 0x58, 2);
    write_u32_at(&mut dex, 0x5c, method_ids_off as u32);
    write_u32_at(&mut dex, 0x60, 1);
    write_u32_at(&mut dex, 0x64, class_defs_off as u32);
    write_u32_at(&mut dex, 0x68, data_size);
    write_u32_at(&mut dex, 0x6c, data_off as u32);
    dex[0..8].copy_from_slice(b"dex\n035\0");

    let mut string_id_cursor = string_ids_off;
    for offset in string_offsets {
        write_u32_at(&mut dex, string_id_cursor, data_off as u32 + offset);
        string_id_cursor += 4;
    }
    write_u32_at(&mut dex, class_defs_off, 0);
    write_u32_at(&mut dex, class_defs_off + 4, 1);
    write_u32_at(&mut dex, class_defs_off + 8, 1);
    write_u32_at(&mut dex, class_defs_off + 12, 0);
    write_u32_at(&mut dex, class_defs_off + 16, NO_INDEX);
    write_u32_at(&mut dex, class_defs_off + 20, 0);
    write_u32_at(&mut dex, class_defs_off + 24, class_data_off);
    write_u32_at(&mut dex, class_defs_off + 28, 0);
    dex
}

pub fn build_minimal_view_dex(class_name: &str, superclass_name: &str) -> Vec<u8> {
    let strings = vec![
        "V".to_string(),
        class_name.to_string(),
        superclass_name.to_string(),
        "<init>".to_string(),
        "onCreate".to_string(),
        "Lcom/droidnest/runtime/ViewFactory;".to_string(),
        "Landroid/app/Activity;".to_string(),
        "Landroid/view/ViewGroup;".to_string(),
        "Hello from DroidNest".to_string(),
        "Tap me".to_string(),
        "column".to_string(),
        "text".to_string(),
        "button".to_string(),
        "addView".to_string(),
        "setContentView".to_string(),
    ];
    let class_name_index = 1u32;
    let superclass_name_index = 2u32;
    let void_name_index = 0u32;
    let mut dex = vec![0u8; 0x70];
    let string_ids_off = dex.len();
    dex.resize(dex.len() + strings.len() * 4, 0);
    align_vec(&mut dex, 4);
    let type_ids_off = dex.len();
    for index in [
        class_name_index,
        superclass_name_index,
        void_name_index,
        5u32,
        6u32,
        7u32,
    ] {
        append_u32(&mut dex, index);
    }
    align_vec(&mut dex, 4);
    let proto_ids_off = dex.len();
    append_u32(&mut dex, void_name_index);
    append_u32(&mut dex, 2);
    append_u32(&mut dex, 0);
    align_vec(&mut dex, 4);
    let method_ids_off = dex.len();
    for (class_index, name_index) in [
        (0u16, 3u32),
        (0u16, 4u32),
        (3u16, 10u32),
        (3u16, 11u32),
        (3u16, 12u32),
        (5u16, 13u32),
        (4u16, 14u32),
    ] {
        append_u16(&mut dex, class_index);
        append_u16(&mut dex, 0);
        append_u32(&mut dex, name_index);
    }
    align_vec(&mut dex, 4);
    let class_defs_off = dex.len();
    dex.resize(dex.len() + 32, 0);
    align_vec(&mut dex, 4);
    let data_off = dex.len();

    let mut string_offsets = Vec::with_capacity(strings.len());
    for string in &strings {
        string_offsets.push((dex.len() - data_off) as u32);
        append_uleb128(&mut dex, string.encode_utf16().count() as u32);
        dex.extend_from_slice(string.as_bytes());
        dex.push(0);
    }
    align_vec(&mut dex, 4);
    let direct_code_off = dex.len() as u32;
    append_code_item(&mut dex, 1, 0, &[0x000e]);
    align_vec(&mut dex, 4);
    let virtual_code_off = dex.len() as u32;
    append_code_item(
        &mut dex,
        3,
        1,
        &[
            0x0108, 2, 0x0071, 2, 0, 0x000c, 0x011a, 8, 0x1071, 3, 1, 0x010c, 0x206e, 5, 0x0010,
            0x000c, 0x011a, 9, 0x1071, 4, 1, 0x010c, 0x206e, 5, 0x0010, 0x000c, 0x206e, 6, 2,
            0x000e,
        ],
    );
    align_vec(&mut dex, 4);
    let class_data_off = dex.len() as u32;
    append_uleb128(&mut dex, 0);
    append_uleb128(&mut dex, 0);
    append_uleb128(&mut dex, 1);
    append_uleb128(&mut dex, 1);
    append_uleb128(&mut dex, 0);
    append_uleb128(&mut dex, 1);
    append_uleb128(&mut dex, direct_code_off);
    append_uleb128(&mut dex, 1);
    append_uleb128(&mut dex, 1);
    append_uleb128(&mut dex, virtual_code_off);

    let file_size = dex.len() as u32;
    let data_size = file_size - data_off as u32;
    write_u32_at(&mut dex, 0x20, file_size);
    write_u32_at(&mut dex, 0x24, 0x70);
    write_u32_at(&mut dex, 0x28, 0x1234_5678);
    write_u32_at(&mut dex, 0x38, strings.len() as u32);
    write_u32_at(&mut dex, 0x3c, string_ids_off as u32);
    write_u32_at(&mut dex, 0x40, 6);
    write_u32_at(&mut dex, 0x44, type_ids_off as u32);
    write_u32_at(&mut dex, 0x48, 1);
    write_u32_at(&mut dex, 0x4c, proto_ids_off as u32);
    write_u32_at(&mut dex, 0x50, 0);
    write_u32_at(&mut dex, 0x54, 0);
    write_u32_at(&mut dex, 0x58, 7);
    write_u32_at(&mut dex, 0x5c, method_ids_off as u32);
    write_u32_at(&mut dex, 0x60, 1);
    write_u32_at(&mut dex, 0x64, class_defs_off as u32);
    write_u32_at(&mut dex, 0x68, data_size);
    write_u32_at(&mut dex, 0x6c, data_off as u32);
    dex[0..8].copy_from_slice(b"dex\n035\0");

    let mut string_id_cursor = string_ids_off;
    for offset in string_offsets {
        write_u32_at(&mut dex, string_id_cursor, data_off as u32 + offset);
        string_id_cursor += 4;
    }
    write_u32_at(&mut dex, class_defs_off, 0);
    write_u32_at(&mut dex, class_defs_off + 4, 1);
    write_u32_at(&mut dex, class_defs_off + 8, 1);
    write_u32_at(&mut dex, class_defs_off + 12, 0);
    write_u32_at(&mut dex, class_defs_off + 16, NO_INDEX);
    write_u32_at(&mut dex, class_defs_off + 20, 0);
    write_u32_at(&mut dex, class_defs_off + 24, class_data_off);
    write_u32_at(&mut dex, class_defs_off + 28, 0);
    dex
}

fn append_return_void_code(output: &mut Vec<u8>) {
    append_code_item(output, 1, 0, &[0x000e]);
}

fn append_code_item(
    output: &mut Vec<u8>,
    registers_size: u16,
    ins_size: u16,
    instructions: &[u16],
) {
    append_u16(output, registers_size);
    append_u16(output, ins_size);
    append_u16(output, 0);
    append_u16(output, 0);
    append_u32(output, 0);
    append_u32(output, instructions.len() as u32);
    for instruction in instructions {
        append_u16(output, *instruction);
    }
}

fn append_uleb128(output: &mut Vec<u8>, mut value: u32) {
    loop {
        let mut byte = (value & 0x7f) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
        }
        output.push(byte);
        if value == 0 {
            return;
        }
    }
}

fn align_vec(output: &mut Vec<u8>, alignment: usize) {
    while !output.len().is_multiple_of(alignment) {
        output.push(0);
    }
}

fn append_u16(output: &mut Vec<u8>, value: u16) {
    output.extend_from_slice(&value.to_le_bytes());
}

fn append_u32(output: &mut Vec<u8>, value: u32) {
    output.extend_from_slice(&value.to_le_bytes());
}

fn write_u32_at(output: &mut [u8], offset: usize, value: u32) {
    output[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

pub fn write_zip(path: &Path, entries: &[(&str, &[u8])], compressed: bool) {
    let file = File::create(path).expect("create zip fixture");
    let mut writer = ZipWriter::new(file);
    let compression_method = if compressed {
        CompressionMethod::Deflated
    } else {
        CompressionMethod::Stored
    };
    let options = SimpleFileOptions::default().compression_method(compression_method);
    for (name, content) in entries {
        writer.start_file(*name, options).expect("start zip entry");
        writer.write_all(content).expect("write zip entry");
    }
    writer.finish().expect("finish zip fixture");
}
