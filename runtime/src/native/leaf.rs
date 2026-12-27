// A self-contained Android DSO may supply bounded arithmetic and string functions.
// The host never maps executable memory or jumps to a guest address.
use std::collections::{BTreeMap, BTreeSet};

use elf::{ElfBytes, abi, endian::LittleEndian, section::SectionHeader};

use super::{Function, NativeProbe, ReadBudget, arithmetic::Leaf, metadata, strings::StringMethod};
use crate::{DexFile, DexMethod};

const ARM64: &str = "arm64-v8a";
const MAX_BYTES: u64 = 1024 * 1024;
const MAX_METHODS: usize = 32;

pub(crate) struct Bindings {
    library: String,
    owner: String,
    functions: BTreeMap<u32, Function>,
}

impl Bindings {
    pub fn owns(&self, owner: &str, library: &str) -> bool {
        self.owner == owner && self.library == library
    }

    pub fn function(&self, method: u32) -> Option<&Function> {
        self.functions.get(&method)
    }
}

fn eligible(dex: &DexFile, method: &DexMethod) -> bool {
    method.code.is_none()
        && method.access_flags & (0x100 | 0x8 | 0x20 | 0x400 | 0x20000) == 0x108
        && dex
            .method_reference(method.method_index)
            .is_some_and(|signature| {
                StringMethod::supports(signature)
                    || signature.return_type == "I"
                        && signature.parameter_types.len() <= 6
                        && signature.parameter_types.iter().all(|ty| ty == "I")
            })
}

impl NativeProbe {
    pub(crate) fn has_candidate(dex: &DexFile, abis: &[String]) -> bool {
        abis.iter().any(|abi| abi == ARM64)
            && dex.classes.iter().any(|c| {
                c.find_method("<clinit>").is_some()
                    && c.methods.iter().any(|method| eligible(dex, method))
            })
    }

    pub(crate) fn bind(&mut self, dex: &DexFile, owner: &str, library: &str) -> Option<Bindings> {
        // CriticalNative omits both JNI prefix arguments. Until the annotation
        // directory is decoded per method, decline the entire marked DEX.
        if dex.contains_type("Ldalvik/annotation/optimization/CriticalNative;") {
            return None;
        }
        let class = dex.find_class(owner)?;
        let mut methods = Vec::new();
        for method in class.methods.iter().filter(|m| m.access_flags & 0x100 != 0) {
            if methods.len() == MAX_METHODS
                || !eligible(dex, method)
                || method.declaring_class != owner
            {
                return None;
            }
            methods.push(method);
        }
        if methods.is_empty() {
            return None;
        }
        let path = format!("lib/{ARM64}/lib{library}.so");
        let entry = self.0.by_name(&path).ok()?;
        let bytes = ReadBudget {
            packed: MAX_BYTES,
            unpacked: MAX_BYTES,
        }
        .read(entry.compressed_size(), entry.size(), entry)
        .ok()?;
        let functions = bind_image(&bytes, dex, &methods)?;
        Some(Bindings {
            owner: owner.into(),
            library: library.into(),
            functions,
        })
    }
}

// Require that the bytes in the section table agree with the unique file-backed
// load segment. Ambiguous or writable code is outside this interpreter.
fn mapped(
    elf: &ElfBytes<'_, LittleEndian>,
    section: &SectionHeader,
    executable: bool,
) -> Option<()> {
    let end = section.sh_addr.checked_add(section.sh_size)?;
    let mut loads = elf.segments()?.iter().filter(|p| {
        p.p_type == abi::PT_LOAD
            && p.p_vaddr < end
            && p.p_vaddr.saturating_add(p.p_memsz) > section.sh_addr
    });
    let load = loads.next()?;
    let relative = section.sh_addr.checked_sub(load.p_vaddr)?;
    if loads.next().is_some()
        || load.p_offset.checked_add(relative)? != section.sh_offset
        || relative.checked_add(section.sh_size)? > load.p_filesz
        || section.sh_flags & u64::from(abi::SHF_ALLOC) == 0
        || load.p_flags & abi::PF_R == 0
        || (executable
            && (load.p_flags & abi::PF_X == 0 || section.sh_flags & u64::from(abi::SHF_WRITE) != 0))
    {
        return None;
    }
    Some(())
}

fn standalone(elf: &ElfBytes<'_, LittleEndian>) -> Option<()> {
    let sections = elf.section_headers()?;
    if elf.ehdr.e_entry != 0
        || elf.segments()?.len() > 32
        || sections.iter().any(|s| {
            matches!(
                s.sh_type,
                abi::SHT_INIT_ARRAY
                    | abi::SHT_FINI_ARRAY
                    | abi::SHT_PREINIT_ARRAY
                    | abi::SHT_REL
                    | abi::SHT_RELA
                    | abi::SHT_GNU_VERSYM
            )
        })
    {
        return None;
    }
    let unique = |kind| {
        let mut matching = sections.iter().filter(|s| s.sh_type == kind);
        let s = matching.next()?;
        matching.next().is_none().then_some(s)
    };
    let dynamic = unique(abi::SHT_DYNAMIC)?;
    let symbols = unique(abi::SHT_DYNSYM)?;
    if symbols.sh_link != dynamic.sh_link {
        return None;
    }
    let strings = sections.get(symbols.sh_link as usize).ok()?;
    for s in [&dynamic, &symbols, &strings] {
        mapped(elf, s, false)?;
    }
    let mut found = false;
    let mut previous_end = 0;
    for p in elf.segments()?.iter() {
        elf.segment_data(&p).ok()?;
        if p.p_flags & abi::PF_X != 0 && p.p_flags & abi::PF_W != 0 {
            return None;
        }
        match p.p_type {
            abi::PT_DYNAMIC
                if !found
                    && p.p_vaddr == dynamic.sh_addr
                    && p.p_offset == dynamic.sh_offset
                    && p.p_filesz == dynamic.sh_size =>
            {
                found = true
            }
            abi::PT_LOAD => {
                // Accept a disjoint, ordered 4 KiB page layout only.
                if !p.p_align.is_power_of_two()
                    || p.p_align < 4096
                    || p.p_offset % p.p_align != p.p_vaddr % p.p_align
                    || p.p_filesz > p.p_memsz
                    || p.p_vaddr < previous_end
                {
                    return None;
                }
                previous_end = p.p_vaddr.checked_add(p.p_memsz)?.checked_add(4095)? & !4095;
            }
            abi::PT_PHDR
            | abi::PT_GNU_RELRO
            | abi::PT_GNU_EH_FRAME
            | abi::PT_GNU_STACK
            | abi::PT_NOTE => {}
            _ => return None,
        }
    }
    if !found {
        return None;
    }
    let mut seen = BTreeSet::new();
    for entry in elf.dynamic().ok()??.iter() {
        let value = entry.d_val();
        if !seen.insert(entry.d_tag) {
            return None;
        }
        match entry.d_tag {
            abi::DT_NULL => break,
            abi::DT_SYMTAB if value == symbols.sh_addr => {}
            abi::DT_SYMENT if value == symbols.sh_entsize => {}
            abi::DT_STRTAB if value == strings.sh_addr => {}
            abi::DT_STRSZ if value == strings.sh_size => {}
            abi::DT_FLAGS if value & !(abi::DF_BIND_NOW as u64) == 0 => {}
            abi::DT_FLAGS_1 if value & !(abi::DF_1_NOW as u64) == 0 => {}
            abi::DT_HASH => verify_lookup(elf, &unique(abi::SHT_HASH)?, value)?,
            abi::DT_GNU_HASH => verify_lookup(elf, &unique(abi::SHT_GNU_HASH)?, value)?,
            abi::DT_SONAME | abi::DT_BIND_NOW => {}
            _ => return None,
        }
    }
    if !seen.contains(&abi::DT_HASH) && !seen.contains(&abi::DT_GNU_HASH) {
        return None;
    }
    [
        abi::DT_NULL,
        abi::DT_SYMTAB,
        abi::DT_SYMENT,
        abi::DT_STRTAB,
        abi::DT_STRSZ,
    ]
    .iter()
    .all(|tag| seen.contains(tag))
    .then_some(())
}

fn verify_lookup(
    elf: &ElfBytes<'_, LittleEndian>,
    section: &SectionHeader,
    address: u64,
) -> Option<()> {
    use elf::{
        file::Class,
        hash::{GnuHashTable, SysVHashTable},
    };
    mapped(elf, section, false)?;
    if section.sh_addr != address
        || elf
            .section_headers()?
            .get(section.sh_link as usize)
            .ok()?
            .sh_type
            != abi::SHT_DYNSYM
    {
        return None;
    }
    let (data, compression) = elf.section_data(section).ok()?;
    let (symbols, strings) = elf.dynamic_symbol_table().ok()??;
    if compression.is_some() || symbols.len() > MAX_METHODS + 1 || data.len() > 4096 {
        return None;
    }
    let word =
        |at: usize| Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?) as usize);
    let buckets = word(0)?;
    if buckets == 0 || buckets > 1024 {
        return None;
    }
    if section.sh_type == abi::SHT_GNU_HASH {
        let bloom = word(8)?;
        if word(4)? != 1
            || bloom > 512
            || !bloom.is_power_of_two()
            || word(12)? >= 32
            || data.len() != 16 + 8 * bloom + 4 * (buckets + symbols.len().checked_sub(1)?)
        {
            return None;
        }
        let table = GnuHashTable::new(LittleEndian, Class::ELF64, data).ok()?;
        for (index, symbol) in symbols.iter().enumerate().skip(1) {
            let name = strings.get_raw(symbol.st_name as usize).ok()?;
            if table.find(name, &symbols, &strings).ok()??.0 != index {
                return None;
            }
        }
    } else {
        if word(4)? != symbols.len() || data.len() != 8 + 4 * (buckets + symbols.len()) {
            return None;
        }
        let table = SysVHashTable::new(LittleEndian, Class::ELF64, data).ok()?;
        for (index, symbol) in symbols.iter().enumerate().skip(1) {
            let name = strings.get_raw(symbol.st_name as usize).ok()?;
            if table.find(name, &symbols, &strings).ok()??.0 != index {
                return None;
            }
        }
    }
    Some(())
}

fn bind_image(
    bytes: &[u8],
    dex: &DexFile,
    methods: &[&DexMethod],
) -> Option<BTreeMap<u32, Function>> {
    // Reuse the diagnostic parser's ABI, visibility, version and name checks.
    let info = metadata::analyze(bytes, ARM64, dex, methods).ok()?;
    if info.jni_on_load
        || !info.dependencies.is_empty()
        || info.jni_exports != methods.len()
        || info.matches.len() != methods.len()
    {
        return None;
    }
    let elf = ElfBytes::<LittleEndian>::minimal_parse(bytes).ok()?;
    standalone(&elf)?;
    let (symbols, names) = elf.dynamic_symbol_table().ok()??;
    if symbols.len() != methods.len() + 1 {
        return None;
    }
    let mut exports = BTreeMap::new();
    for symbol in symbols.iter().skip(1) {
        if symbol.st_bind() != abi::STB_GLOBAL || symbol.st_value % 4 != 0 {
            return None;
        }
        let section = elf.section_headers()?.get(symbol.st_shndx as usize).ok()?;
        mapped(&elf, &section, true)?;
        let start = usize::try_from(symbol.st_value.checked_sub(section.sh_addr)?).ok()?;
        let end = start.checked_add(usize::try_from(symbol.st_size).ok()?)?;
        let code = elf.section_data(&section).ok()?.0.get(start..end)?;
        let name = names.get(symbol.st_name as usize).ok()?;
        if exports.insert(name, (symbol.st_value, code)).is_some() {
            return None;
        }
    }
    let mut functions = BTreeMap::new();
    for (method, binding) in methods.iter().zip(&info.matches) {
        let signature = dex.method_reference(method.method_index)?;
        let (address, code) = exports.remove(binding.symbol.as_str())?;
        let function = if StringMethod::supports(signature) {
            Function::Strings(StringMethod::decode(code, address, signature, |at| {
                literal(&elf, at)
            })?)
        } else {
            Function::Integer(Leaf::decode(code, signature.parameter_types.len())?)
        };
        functions.insert(method.method_index, function);
    }
    (exports.is_empty() && functions.len() == methods.len()).then_some(functions)
}

// Only resolve ADR in the read-only, allocated string section of this ELF.
// Neither the literal nor any guest-provided offset becomes a host pointer.
fn literal<'a>(elf: &ElfBytes<'a, LittleEndian>, address: u64) -> Option<&'a [u8]> {
    let mut candidates = elf.section_headers()?.iter().filter(|s| {
        address >= s.sh_addr
            && address - s.sh_addr < s.sh_size
            && s.sh_flags & u64::from(abi::SHF_ALLOC) != 0
    });
    let section = candidates.next()?;
    if candidates.next().is_some()
        || section.sh_type != abi::SHT_PROGBITS
        || section.sh_flags & u64::from(abi::SHF_WRITE | abi::SHF_EXECINSTR | abi::SHF_COMPRESSED)
            != 0
        || section.sh_flags & u64::from(abi::SHF_STRINGS) == 0
        || section.sh_entsize != 1
    {
        return None;
    }
    mapped(elf, &section, false)?;
    let segment = elf.segments()?.iter().find(|s| {
        s.p_type == abi::PT_LOAD && address >= s.p_vaddr && address - s.p_vaddr < s.p_filesz
    })?;
    if segment.p_flags != abi::PF_R {
        return None;
    }
    let bytes = elf
        .section_data(&section)
        .ok()?
        .0
        .get(usize::try_from(address - section.sh_addr).ok()?..)?;
    let len = bytes.iter().take(4097).position(|&b| b == 0)?;
    Some(&bytes[..len])
}
