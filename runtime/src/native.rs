// Guest code is validated and interpreted as data, never mapped as host code.
mod arithmetic;
mod leaf;
mod strings;
pub(crate) use leaf::Bindings;
mod metadata;

use crate::{DexFile, InterpreterError};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::Read;
use zip::ZipArchive;

#[derive(Clone, Copy)]
pub(crate) enum Argument<'a> {
    Null,
    Int(i32),
    Text(&'a std::sync::Arc<str>),
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ReturnValue {
    Int(i32),
    Text(std::sync::Arc<str>),
    Null,
}

pub(crate) enum Function {
    Integer(arithmetic::Leaf),
    Strings(strings::StringMethod),
}

impl Function {
    pub fn call(&self, arguments: &[Argument<'_>]) -> Option<(ReturnValue, u32)> {
        match self {
            Self::Integer(leaf) => {
                let mut input = [0; 6];
                for (slot, arg) in input.get_mut(..arguments.len())?.iter_mut().zip(arguments) {
                    let Argument::Int(n) = arg else { return None };
                    *slot = *n;
                }
                Some((
                    ReturnValue::Int(leaf.call(&input[..arguments.len()])?),
                    leaf.cost(),
                ))
            }
            Self::Strings(method) => method.call(arguments),
        }
    }
}

const LIBRARY_LIMIT: u64 = 32 * 1024 * 1024;
const TOTAL_LIMIT: u64 = 64 * 1024 * 1024;
const MAX_ABIS: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeReport {
    library: String,
    class_descriptor: String,
    declared_native_methods: usize,
    status: ReportStatus,
    variants: Vec<Variant>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ReportStatus {
    Present,
    NotPackaged,
    LimitExceeded,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Variant {
    abi: String,
    #[serde(flatten)]
    analysis: Analysis,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum Analysis {
    Inspected(Metadata),
    InvalidElf,
    MetadataUnavailable,
    AbiMismatch,
    UnsupportedAbi,
    LimitExceeded,
    Unreadable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Metadata {
    dependencies: Vec<String>,
    jni_on_load: bool,
    jni_exports: usize,
    matches: Vec<SymbolMatch>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct SymbolMatch {
    method: String,
    descriptor: String,
    symbol: String,
}

pub struct NativeProbe(pub(crate) ZipArchive<File>);

impl NativeProbe {
    pub fn for_failure(self, dex: &DexFile, error: &InterpreterError) -> Option<NativeReport> {
        let mut archive = self.0;
        let (library, class) = match error {
            InterpreterError::Startup(failure)
                if failure.cause == "native_library_unsupported"
                    && failure.operation == "Ljava/lang/System;->loadLibrary" =>
            {
                let (caller, _) = failure.method.as_deref()?.split_once("->")?;
                (failure.library.as_deref()?, caller)
            }
            InterpreterError::NativeLibrary {
                caller,
                operation,
                library: Some(library),
            } if operation == "Ljava/lang/System;->loadLibrary" => (
                library.as_str(),
                dex.method_reference(*caller)?.declaring_class.as_str(),
            ),
            _ => return None,
        };
        if class.len() > 1024 || library.len() > 128 {
            return None;
        }
        let loader = dex.find_class(class)?;
        let declarations = loader
            .methods
            .iter()
            .filter(|m| m.access_flags & 0x100 != 0 && m.code.is_none());
        let mut report = NativeReport {
            library: library.into(),
            class_descriptor: class.into(),
            declared_native_methods: declarations.clone().count(),
            status: ReportStatus::NotPackaged,
            variants: vec![],
        };
        if report.declared_native_methods > 512 {
            report.status = ReportStatus::LimitExceeded;
            return Some(report);
        }
        let methods = declarations.collect::<Vec<_>>();
        let file = format!("lib{library}.so");
        let mut entries = Vec::new();
        for (index, entry) in archive.file_names().enumerate() {
            let Ok(name) = entry else { continue };
            let Some((abi, filename)) = name.strip_prefix("lib/").and_then(|s| s.split_once('/'))
            else {
                continue;
            };
            if filename.contains('/')
                || filename != file
                || abi.is_empty()
                || abi.len() > 40
                || !abi
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            {
                continue;
            }
            if entries.len() == MAX_ABIS {
                report.status = ReportStatus::LimitExceeded;
                return Some(report);
            }
            entries.push((abi.to_string(), index));
        }
        report.status = if entries.is_empty() {
            ReportStatus::NotPackaged
        } else {
            ReportStatus::Present
        };
        entries.sort_unstable();
        let mut budget = ReadBudget {
            packed: TOTAL_LIMIT,
            unpacked: TOTAL_LIMIT,
        };
        for (abi, index) in entries {
            let result = archive
                .by_index(index)
                .map_err(|_| Analysis::Unreadable)
                .and_then(|entry| budget.read(entry.compressed_size(), entry.size(), entry))
                .and_then(|bytes| metadata::analyze(&bytes, &abi, dex, &methods));
            let analysis = match result {
                Ok(metadata) => Analysis::Inspected(metadata),
                Err(status) => status,
            };
            report.variants.push(Variant { abi, analysis });
        }
        Some(report)
    }
}

// An entry may consume its entire compressed input before producing a byte.
// Charge that input up front and bound the decoder output separately.
struct ReadBudget {
    packed: u64,
    unpacked: u64,
}

impl ReadBudget {
    fn read(&mut self, compressed: u64, size: u64, entry: impl Read) -> Result<Vec<u8>, Analysis> {
        if self.unpacked == 0
            || size > LIBRARY_LIMIT.min(self.unpacked)
            || compressed > LIBRARY_LIMIT.min(self.packed)
        {
            return Err(Analysis::LimitExceeded);
        }
        self.packed -= compressed;
        let mut data = Vec::new();
        let read = entry
            .take((size + 1).min(self.unpacked))
            .read_to_end(&mut data);
        self.unpacked -= data.len() as u64;
        if read.is_err() || data.len() as u64 != size {
            return Err(Analysis::Unreadable);
        }
        Ok(data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn budgets_apply_to_both_directions_even_when_the_member_is_corrupt() {
        let mut budget = ReadBudget {
            packed: 10,
            unpacked: 6,
        };
        assert_eq!(budget.read(6, 2, &b"x"[..]), Err(Analysis::Unreadable));
        assert_eq!(budget.read(5, 1, &b"x"[..]), Err(Analysis::LimitExceeded));
        assert_eq!(
            budget.read(1, 6, &b"123456"[..]),
            Err(Analysis::LimitExceeded)
        );
        assert_eq!(budget.read(4, 4, &b"1234"[..]).unwrap(), b"1234");
        assert_eq!(budget.read(1, 1, &b"x"[..]), Err(Analysis::LimitExceeded));
    }
}
