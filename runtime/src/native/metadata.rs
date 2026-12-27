use super::{Analysis, Metadata, SymbolMatch};
use crate::{DexFile, DexMethod, DexMethodReference};
use elf::{ElfBytes, abi, endian::LittleEndian, file::Class, section::SectionHeader};
use std::collections::BTreeSet;
use std::fmt::Write;

impl From<elf::ParseError> for Analysis {
    fn from(_: elf::ParseError) -> Self {
        Self::InvalidElf
    }
}

// JNI escapes non-ASCII characters as UTF-16 code units, including each
// surrogate of a supplementary character.
fn mangle(text: &str) -> String {
    let mut out = String::new();
    for unit in text.encode_utf16() {
        match unit {
            47 => out.push('_'),
            95 => out.push_str("_1"),
            59 => out.push_str("_2"),
            91 => out.push_str("_3"),
            n if n < 128 && (n as u8).is_ascii_alphanumeric() => out.push(n as u8 as char),
            n => write!(&mut out, "_0{n:04x}").unwrap(),
        }
    }
    out
}

fn matching_symbol(
    method: &DexMethodReference,
    exports: &BTreeSet<&str>,
) -> Result<Option<SymbolMatch>, Analysis> {
    let owner = method
        .declaring_class
        .strip_prefix('L')
        .and_then(|s| s.strip_suffix(';'))
        .ok_or(Analysis::MetadataUnavailable)?;
    if owner.len()
        + method.name.len()
        + method.return_type.len()
        + method
            .parameter_types
            .iter()
            .map(String::len)
            .sum::<usize>()
        > 1024
    {
        return Err(Analysis::LimitExceeded);
    }
    let short = format!("Java_{}_{}", mangle(owner), mangle(&method.name));
    let params = method.parameter_types.concat();
    let symbol = if exports.contains(short.as_str()) {
        short
    } else {
        let long = format!("{short}__{}", mangle(&params));
        if !exports.contains(long.as_str()) {
            return Ok(None);
        }
        long
    };
    Ok(Some(SymbolMatch {
        method: method.name.clone(),
        descriptor: format!("({params}){}", method.return_type),
        symbol,
    }))
}

fn string_bytes<'a>(
    elf: &ElfBytes<'a, LittleEndian>,
    source: &SectionHeader,
) -> Result<&'a [u8], Analysis> {
    let linked = elf
        .section_headers()
        .ok_or(Analysis::MetadataUnavailable)?
        .get(source.sh_link as usize)?;
    if linked.sh_type != abi::SHT_STRTAB {
        return Err(Analysis::InvalidElf);
    }
    let (bytes, compression) = elf.section_data(&linked)?;
    if compression.is_some() {
        return Err(Analysis::MetadataUnavailable);
    }
    Ok(bytes)
}

fn cstr(table: &[u8], offset: usize) -> Result<&[u8], Analysis> {
    let tail = table.get(offset..).ok_or(Analysis::InvalidElf)?;
    match tail.iter().take(1025).position(|&b| b == 0) {
        Some(n) => Ok(&tail[..n]),
        None if tail.len() > 1024 => Err(Analysis::LimitExceeded),
        None => Err(Analysis::InvalidElf),
    }
}

pub(super) fn analyze(
    bytes: &[u8],
    arch: &str,
    dex: &DexFile,
    methods: &[&DexMethod],
) -> Result<Metadata, Analysis> {
    let elf = ElfBytes::<LittleEndian>::minimal_parse(bytes)?;
    if elf.ehdr.e_type != abi::ET_DYN {
        return Err(Analysis::InvalidElf);
    }
    let expected = match arch {
        "arm64-v8a" => (Class::ELF64, abi::EM_AARCH64),
        "x86_64" => (Class::ELF64, abi::EM_X86_64),
        "x86" => (Class::ELF32, abi::EM_386),
        "armeabi" | "armeabi-v7a" => (Class::ELF32, abi::EM_ARM),
        "riscv64" => (Class::ELF64, abi::EM_RISCV),
        _ => return Err(Analysis::UnsupportedAbi),
    };
    if expected != (elf.ehdr.class, elf.ehdr.e_machine) {
        return Err(Analysis::AbiMismatch);
    }
    let sections = elf.section_headers().ok_or(Analysis::MetadataUnavailable)?;
    if sections.len() > 4096 {
        return Err(Analysis::LimitExceeded);
    }
    let section = |kind| {
        let entry = sections
            .iter()
            .find(|s| s.sh_type == kind)
            .ok_or(Analysis::MetadataUnavailable)?;
        if entry.sh_flags & u64::from(abi::SHF_COMPRESSED) != 0
            || entry.sh_entsize == 0
            || entry.sh_size % entry.sh_entsize != 0
        {
            return Err(Analysis::InvalidElf);
        }
        Ok(entry)
    };
    let dynamic_names = string_bytes(&elf, &section(abi::SHT_DYNAMIC)?)?;
    let dynamic = elf.dynamic()?.ok_or(Analysis::MetadataUnavailable)?;
    if dynamic.len() > 4096 {
        return Err(Analysis::LimitExceeded);
    }
    let mut dependencies = Vec::new();
    let mut terminated = false;
    for entry in dynamic.iter() {
        if entry.d_tag == abi::DT_NULL {
            terminated = true;
            break;
        }
        if entry.d_tag != abi::DT_NEEDED {
            continue;
        }
        let name = cstr(
            dynamic_names,
            usize::try_from(entry.d_val()).map_err(|_| Analysis::InvalidElf)?,
        )?;
        if dependencies.len() >= 64 || name.len() > 256 {
            return Err(Analysis::LimitExceeded);
        }
        if name.is_empty()
            || !name
                .iter()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'.' | b'-' | b'_'))
        {
            return Err(Analysis::MetadataUnavailable);
        }
        dependencies.push(String::from_utf8(name.to_vec()).map_err(|_| Analysis::InvalidElf)?);
    }
    if !terminated {
        return Err(Analysis::InvalidElf);
    }
    let names = string_bytes(&elf, &section(abi::SHT_DYNSYM)?)?;
    let (symbols, _) = elf
        .dynamic_symbol_table()?
        .ok_or(Analysis::MetadataUnavailable)?;
    if symbols.len() > 65536 {
        return Err(Analysis::LimitExceeded);
    }
    // An unversioned JNI lookup sees only the default symbol version.
    let versions = if let Some(header) = sections.iter().find(|s| s.sh_type == abi::SHT_GNU_VERSYM)
    {
        let linked = sections.get(header.sh_link as usize)?;
        let (data, compressed) = elf.section_data(&header)?;
        if linked.sh_type != abi::SHT_DYNSYM
            || compressed.is_some()
            || header.sh_entsize != 2
            || data.len() != symbols.len() * 2
        {
            return Err(Analysis::InvalidElf);
        }
        Some(data)
    } else {
        None
    };
    let mut exports = BTreeSet::new();
    let mut jni_on_load = false;
    for (index, symbol) in symbols.iter().enumerate() {
        if symbol.is_undefined()
            || symbol.st_symtype() != abi::STT_FUNC
            || !matches!(symbol.st_bind(), abi::STB_GLOBAL | abi::STB_WEAK)
            || !matches!(symbol.st_vis(), abi::STV_DEFAULT | abi::STV_PROTECTED)
        {
            continue;
        }
        if let Some(versions) = versions {
            let version = u16::from_le_bytes([versions[2 * index], versions[2 * index + 1]]);
            if version & 0x8000 != 0 || version == abi::VER_NDX_LOCAL {
                continue;
            }
        }
        let name = cstr(names, symbol.st_name as usize)?;
        if !name.starts_with(b"Java_") && name != b"JNI_OnLoad" {
            continue;
        }
        if symbol.st_shndx >= abi::SHN_LORESERVE {
            continue;
        }
        let code = sections.get(symbol.st_shndx as usize)?;
        let required = u64::from(abi::SHF_ALLOC | abi::SHF_EXECINSTR);
        if code.sh_flags & required != required || code.sh_type != abi::SHT_PROGBITS {
            continue;
        }
        let (body, compressed) = elf.section_data(&code)?;
        let address = if elf.ehdr.e_machine == abi::EM_ARM {
            symbol.st_value & !1
        } else {
            symbol.st_value
        };
        let start = address
            .checked_sub(code.sh_addr)
            .ok_or(Analysis::InvalidElf)?;
        if compressed.is_some()
            || start >= body.len() as u64
            || symbol.st_size > body.len() as u64 - start
        {
            return Err(Analysis::InvalidElf);
        }
        if name == b"JNI_OnLoad" {
            jni_on_load = true;
        } else if let Ok(name) = std::str::from_utf8(name) {
            exports.insert(name);
        }
    }
    let mut matches = Vec::new();
    let mut size = 0;
    for method in methods {
        let signature = dex
            .method_reference(method.method_index)
            .ok_or(Analysis::MetadataUnavailable)?;
        if let Some(found) = matching_symbol(signature, &exports)? {
            size += found.method.len() + found.descriptor.len() + found.symbol.len();
            if size > 32768 || matches.len() >= 128 {
                return Err(Analysis::LimitExceeded);
            }
            matches.push(found);
        }
    }
    Ok(Metadata {
        dependencies,
        jni_on_load,
        jni_exports: exports.len(),
        matches,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn encodes_java_names_and_array_signatures() {
        assert_eq!(mangle("x_y/Foo$Inner"), "x_1y_Foo_00024Inner");
        assert_eq!(mangle("[Ljava/lang/String;"), "_3Ljava_lang_String_2");
        assert_eq!(mangle("界📦"), "_0754c_0d83d_0dce6");
    }
}
