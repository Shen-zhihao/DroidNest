// Small executable fixtures with real DEX method, prototype and class indices.
use super::{
    NO_INDEX, align_vec, append_code_item, append_u16, append_u32, append_uleb128, write_u32_at,
};

pub struct Method<'a> {
    pub owner: u16,
    pub name: &'a str,
    pub params: &'a [u16],
    pub result: u16,
    pub flags: u32,
    pub registers: u16,
    pub body: &'a [u16],
}

pub fn dex(types: &[&str], literals: &[&str], methods: &[Method<'_>]) -> Vec<u8> {
    with_metadata(types, literals, methods, &[], &[])
}

pub fn with_metadata(
    types: &[&str],
    literals: &[&str],
    methods: &[Method<'_>],
    interfaces: &[(u16, u16)],
    // None is a symbolic reference. Some(flags) declares the field in class_data.
    fields: &[(u16, u16, &str, Option<u32>)],
) -> Vec<u8> {
    let mut strings = types.to_vec();
    strings.extend(literals);
    let names = strings.len();
    strings.extend(methods.iter().map(|m| m.name));
    let field_names = strings.len();
    strings.extend(fields.iter().map(|f| f.2));
    let shorties = strings.len();
    let signatures = methods
        .iter()
        .map(|m| {
            std::iter::once(&m.result)
                .chain(m.params)
                .map(|&i| match types[i as usize].as_bytes()[0] {
                    b'[' => 'L',
                    c => char::from(c),
                })
                .collect::<String>()
        })
        .collect::<Vec<_>>();
    strings.extend(signatures.iter().map(String::as_str));
    let classes = (0..types.len() as u16)
        .filter(|&i| {
            methods
                .iter()
                .any(|m| m.owner == i && (!m.body.is_empty() || m.flags & 0x100 != 0))
        })
        .collect::<Vec<_>>();
    let mut dex = vec![0u8; 0x70];
    dex[..8].copy_from_slice(b"dex\n035\0");
    write_u32_at(&mut dex, 0x24, 0x70);
    write_u32_at(&mut dex, 0x28, 0x1234_5678);
    let mut table = |field: usize, count: usize, width: usize| {
        let offset = dex.len();
        write_u32_at(&mut dex, field, count as u32);
        write_u32_at(&mut dex, field + 4, offset as u32);
        dex.resize(offset + count * width, 0);
        offset
    };
    let strings_at = table(0x38, strings.len(), 4);
    let types_at = table(0x40, types.len(), 4);
    let protos_at = table(0x48, methods.len(), 12);
    let fields_at = if fields.is_empty() {
        0
    } else {
        table(0x50, fields.len(), 8)
    };
    let methods_at = table(0x58, methods.len(), 8);
    let classes_at = table(0x60, classes.len(), 32);
    let data = dex.len();
    for (i, text) in strings.iter().enumerate() {
        let offset = dex.len() as u32;
        write_u32_at(&mut dex, strings_at + i * 4, offset);
        append_uleb128(&mut dex, text.len() as u32);
        dex.extend_from_slice(text.as_bytes());
        dex.push(0);
    }
    for i in 0..types.len() {
        write_u32_at(&mut dex, types_at + i * 4, i as u32);
    }
    for (i, &(owner, ty, _, _)) in fields.iter().enumerate() {
        write_u32_at(
            &mut dex,
            fields_at + i * 8,
            u32::from(owner) | (u32::from(ty) << 16),
        );
        write_u32_at(&mut dex, fields_at + i * 8 + 4, (field_names + i) as u32);
    }
    let mut codes = Vec::new();
    for (i, m) in methods.iter().enumerate() {
        write_u32_at(
            &mut dex,
            methods_at + i * 8,
            u32::from(m.owner) | ((i as u32) << 16),
        );
        write_u32_at(&mut dex, methods_at + i * 8 + 4, (names + i) as u32);
        write_u32_at(&mut dex, protos_at + i * 12, (shorties + i) as u32);
        write_u32_at(&mut dex, protos_at + i * 12 + 4, u32::from(m.result));
        let mut words = u16::from(m.flags & 8 == 0);
        if !m.params.is_empty() {
            align_vec(&mut dex, 4);
            let offset = dex.len() as u32;
            write_u32_at(&mut dex, protos_at + i * 12 + 8, offset);
            append_u32(&mut dex, m.params.len() as u32);
            for &idx in m.params {
                append_u16(&mut dex, idx);
                words += if matches!(types[idx as usize], "J" | "D") {
                    2
                } else {
                    1
                };
            }
        }
        align_vec(&mut dex, 4);
        codes.push(if m.body.is_empty() {
            0
        } else {
            dex.len() as u32
        });
        if !m.body.is_empty() {
            append_code_item(&mut dex, m.registers, words, m.body);
        }
    }
    for (i, owner) in classes.into_iter().enumerate() {
        let base = classes_at + i * 32;
        if let Some((_, interface)) = interfaces.iter().find(|(ty, _)| *ty == owner) {
            align_vec(&mut dex, 4);
            let offset = dex.len() as u32;
            write_u32_at(&mut dex, base + 12, offset);
            append_u32(&mut dex, 1);
            append_u16(&mut dex, *interface);
        }
        let offset = dex.len() as u32;
        write_u32_at(&mut dex, base, owner as u32);
        write_u32_at(&mut dex, base + 8, NO_INDEX);
        write_u32_at(&mut dex, base + 16, NO_INDEX);
        write_u32_at(&mut dex, base + 24, offset);
        let defined = methods
            .iter()
            .enumerate()
            .filter(|(_, m)| m.owner == owner && (!m.body.is_empty() || m.flags & 0x100 != 0))
            .collect::<Vec<_>>();
        let field_groups = [true, false].map(|is_static| {
            fields
                .iter()
                .enumerate()
                .filter_map(|(idx, (ty, _, _, flags))| {
                    flags
                        .filter(|f| *ty == owner && (*f & 8 != 0) == is_static)
                        .map(|f| (idx, f))
                })
                .collect::<Vec<_>>()
        });
        for fields in &field_groups {
            append_uleb128(&mut dex, fields.len() as u32);
        }
        for direct in [true, false] {
            append_uleb128(
                &mut dex,
                defined
                    .iter()
                    .filter(|(_, m)| (m.flags & 8 != 0 || m.name == "<init>") == direct)
                    .count() as u32,
            );
        }
        for group in field_groups {
            let mut last = 0;
            for (index, flags) in group {
                append_uleb128(&mut dex, (index - last) as u32);
                append_uleb128(&mut dex, flags);
                last = index;
            }
        }
        for direct in [true, false] {
            let mut last = 0;
            for &(index, m) in &defined {
                if (m.flags & 8 != 0 || m.name == "<init>") == direct {
                    append_uleb128(&mut dex, (index - last) as u32);
                    append_uleb128(&mut dex, m.flags);
                    append_uleb128(&mut dex, codes[index]);
                    last = index;
                }
            }
        }
    }
    let size = dex.len() as u32;
    write_u32_at(&mut dex, 0x20, size);
    write_u32_at(&mut dex, 0x68, size - data as u32);
    write_u32_at(&mut dex, 0x6c, data as u32);
    dex
}
