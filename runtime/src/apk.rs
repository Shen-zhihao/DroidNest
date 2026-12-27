use std::collections::BTreeSet;
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;

use zip::ZipArchive;
use zip::result::ZipError;

use crate::manifest::{ManifestError, ManifestInfo, parse_manifest};
use crate::{ApkInfo, PackageKind};

const MAX_MANIFEST_BYTES: usize = 8 * 1024 * 1024;
const NATIVE_ABI_PREFERENCE: [&str; 6] = [
    "arm64-v8a",
    "armeabi-v7a",
    "armeabi",
    "x86_64",
    "x86",
    "riscv64",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InspectionError {
    UnsupportedPackageKind,
    PackageNotFound,
    NotRegularFile,
    NotZipArchive,
    ManifestMissing,
    ManifestTooLarge,
    ManifestUnreadable,
    ManifestInvalid(String),
    PackageNameMissing,
    Io(String),
}

impl InspectionError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::UnsupportedPackageKind => "unsupported_package_kind",
            Self::PackageNotFound => "package_not_found",
            Self::NotRegularFile => "not_regular_file",
            Self::NotZipArchive => "not_zip_archive",
            Self::ManifestMissing => "manifest_missing",
            Self::ManifestTooLarge => "manifest_too_large",
            Self::ManifestUnreadable => "manifest_unreadable",
            Self::ManifestInvalid(_) => "manifest_invalid",
            Self::PackageNameMissing => "package_name_missing",
            Self::Io(_) => "io_error",
        }
    }
}

impl fmt::Display for InspectionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedPackageKind => {
                write!(formatter, "only APK packages can be inspected")
            }
            Self::PackageNotFound => write!(formatter, "package file does not exist"),
            Self::NotRegularFile => write!(formatter, "package path is not a regular file"),
            Self::NotZipArchive => write!(formatter, "package is not a valid ZIP archive"),
            Self::ManifestMissing => write!(formatter, "AndroidManifest.xml is missing"),
            Self::ManifestTooLarge => {
                write!(formatter, "AndroidManifest.xml exceeds the size limit")
            }
            Self::ManifestUnreadable => {
                write!(formatter, "AndroidManifest.xml could not be read")
            }
            Self::ManifestInvalid(detail) => {
                write!(formatter, "AndroidManifest.xml is invalid: {detail}")
            }
            Self::PackageNameMissing => {
                write!(
                    formatter,
                    "AndroidManifest.xml does not declare a package name"
                )
            }
            Self::Io(detail) => write!(formatter, "package could not be read: {detail}"),
        }
    }
}

impl std::error::Error for InspectionError {}

pub fn inspect_apk(path: &Path) -> Result<ApkInfo, InspectionError> {
    let mut archive = open_apk_archive(path)?;
    let manifest = read_manifest_info(&mut archive)?;
    Ok(package_info(&archive, &manifest))
}

pub(crate) fn read_manifest_info(
    archive: &mut ZipArchive<File>,
) -> Result<ManifestInfo, InspectionError> {
    parse_manifest(&read_manifest(archive)?).map_err(|error| match error {
        ManifestError::Invalid(detail) => InspectionError::ManifestInvalid(detail),
        ManifestError::PackageNameMissing => InspectionError::PackageNameMissing,
    })
}

pub(crate) fn package_info(archive: &ZipArchive<File>, manifest: &ManifestInfo) -> ApkInfo {
    let abis = {
        let mut found_abis = BTreeSet::new();
        for name in archive.file_names() {
            let Ok(name) = name else {
                continue;
            };
            if let Some(abi) = abi_from_library_entry(&name) {
                found_abis.insert(abi.to_string());
            }
        }
        sort_abis(found_abis.into_iter().collect())
    };

    ApkInfo {
        package_name: manifest.package_name.clone(),
        version_code: manifest.version_code,
        version_name: manifest.version_name.clone(),
        abis,
        permissions: manifest.permissions.clone(),
    }
}

pub(crate) fn open_apk_archive(path: &Path) -> Result<ZipArchive<File>, InspectionError> {
    if PackageKind::from_path(path) != Some(PackageKind::Apk) {
        return Err(InspectionError::UnsupportedPackageKind);
    }

    let metadata = match fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err(InspectionError::PackageNotFound);
        }
        Err(error) => return Err(InspectionError::Io(error.to_string())),
    };
    if !metadata.is_file() {
        return Err(InspectionError::NotRegularFile);
    }

    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err(InspectionError::PackageNotFound);
        }
        Err(error) => return Err(InspectionError::Io(error.to_string())),
    };
    match ZipArchive::new(file) {
        Ok(archive) => Ok(archive),
        Err(ZipError::Io(error)) => Err(InspectionError::Io(error.to_string())),
        Err(_) => Err(InspectionError::NotZipArchive),
    }
}

fn read_manifest(archive: &mut ZipArchive<File>) -> Result<Vec<u8>, InspectionError> {
    let mut manifest_entry = match archive.by_name("AndroidManifest.xml") {
        Ok(entry) => entry,
        Err(ZipError::FileNotFound) => return Err(InspectionError::ManifestMissing),
        Err(ZipError::Io(error)) => return Err(InspectionError::Io(error.to_string())),
        Err(_) => return Err(InspectionError::ManifestUnreadable),
    };

    if manifest_entry.size() > MAX_MANIFEST_BYTES as u64 {
        return Err(InspectionError::ManifestTooLarge);
    }

    let mut manifest_bytes =
        Vec::with_capacity((manifest_entry.size() as usize).min(MAX_MANIFEST_BYTES));
    manifest_entry
        .by_ref()
        .take((MAX_MANIFEST_BYTES as u64) + 1)
        .read_to_end(&mut manifest_bytes)
        .map_err(|_| InspectionError::ManifestUnreadable)?;
    if manifest_bytes.len() > MAX_MANIFEST_BYTES {
        return Err(InspectionError::ManifestTooLarge);
    }
    Ok(manifest_bytes)
}

fn abi_from_library_entry(name: &str) -> Option<&str> {
    let relative = name.strip_prefix("lib/")?;
    let (abi, file) = relative.split_once('/')?;
    if abi.is_empty() || file.len() <= 3 || file.contains('/') || !file.ends_with(".so") {
        return None;
    }
    Some(abi)
}

fn sort_abis(mut abis: Vec<String>) -> Vec<String> {
    abis.sort_by(|left, right| {
        abi_rank(left)
            .cmp(&abi_rank(right))
            .then_with(|| left.cmp(right))
    });
    abis
}

fn abi_rank(abi: &str) -> usize {
    NATIVE_ABI_PREFERENCE
        .iter()
        .position(|preferred| *preferred == abi)
        .unwrap_or(NATIVE_ABI_PREFERENCE.len())
}
