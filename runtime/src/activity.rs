use std::fmt;
use std::fs::File;
use std::io::Read;
use std::path::Path;

use zip::ZipArchive;
use zip::result::ZipError;

use crate::apk::{InspectionError, open_apk_archive, package_info, read_manifest_info};
use crate::dex::DexFile;
use crate::manifest::ManifestInfo;
use crate::resources::{ResourceError, ResourceTable, RuntimeResources};
use crate::{ApkInfo, NativeProbe};

const MAX_DEX_BYTES: usize = 256 * 1024 * 1024;
const MAX_RESOURCE_BYTES: usize = 256 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedActivity {
    pub package_name: String,
    pub application_class: String,
    pub class_name: String,
    pub dex_version: String,
    pub declared_method_count: u32,
    pub on_create_code_units: Option<u32>,
    pub dex: DexFile,
    pub resources: Option<RuntimeResources>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActivityLoadError {
    Package(InspectionError),
    LaunchActivityMissing,
    DexMissing,
    DexTooLarge,
    DexUnreadable,
    DexInvalid(String),
    ActivityClassMissing(String),
    ResourcesUnreadable,
    ResourcesInvalid(String),
}

impl ActivityLoadError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Package(error) => error.code(),
            Self::LaunchActivityMissing => "launch_activity_missing",
            Self::DexMissing => "dex_missing",
            Self::DexTooLarge => "dex_too_large",
            Self::DexUnreadable => "dex_unreadable",
            Self::DexInvalid(_) => "dex_invalid",
            Self::ActivityClassMissing(_) => "activity_class_missing",
            Self::ResourcesUnreadable => "resources_unreadable",
            Self::ResourcesInvalid(_) => "resources_invalid",
        }
    }
}

impl fmt::Display for ActivityLoadError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Package(error) => write!(formatter, "{error}"),
            Self::LaunchActivityMissing => {
                write!(formatter, "AndroidManifest.xml has no launchable Activity")
            }
            Self::DexMissing => write!(formatter, "classes.dex is missing from the APK"),
            Self::DexTooLarge => write!(formatter, "DEX files exceed the combined size limit"),
            Self::DexUnreadable => write!(formatter, "DEX file could not be read"),
            Self::DexInvalid(detail) => write!(formatter, "DEX file is invalid: {detail}"),
            Self::ActivityClassMissing(class_name) => {
                write!(
                    formatter,
                    "Activity class is missing from the APK DEX files: {class_name}"
                )
            }
            Self::ResourcesUnreadable => write!(formatter, "resources.arsc could not be read"),
            Self::ResourcesInvalid(detail) => {
                write!(formatter, "resources.arsc is invalid: {detail}")
            }
        }
    }
}

impl std::error::Error for ActivityLoadError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivityState {
    Loaded,
    Created,
    Started,
    Resumed,
    Paused,
    Stopped,
    Destroyed,
}

impl ActivityState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Loaded => "loaded",
            Self::Created => "created",
            Self::Started => "started",
            Self::Resumed => "resumed",
            Self::Paused => "paused",
            Self::Stopped => "stopped",
            Self::Destroyed => "destroyed",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActivityLifecycleError {
    StartFrom(ActivityState),
    StopFrom(ActivityState),
}

impl ActivityLifecycleError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::StartFrom(ActivityState::Resumed) => "activity_already_started",
            Self::StartFrom(_) => "activity_cannot_start",
            Self::StopFrom(ActivityState::Loaded) => "activity_not_running",
            Self::StopFrom(ActivityState::Destroyed) => "activity_destroyed",
            Self::StopFrom(_) => "activity_cannot_stop",
        }
    }
}

impl fmt::Display for ActivityLifecycleError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::StartFrom(state) => {
                write!(formatter, "cannot start Activity from {}", state.as_str())
            }
            Self::StopFrom(state) => {
                write!(formatter, "cannot stop Activity from {}", state.as_str())
            }
        }
    }
}

impl std::error::Error for ActivityLifecycleError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActivityLifecycle {
    class_name: String,
    state: ActivityState,
}

impl ActivityLifecycle {
    pub fn new(class_name: impl Into<String>) -> Self {
        Self {
            class_name: class_name.into(),
            state: ActivityState::Loaded,
        }
    }

    pub fn class_name(&self) -> &str {
        &self.class_name
    }

    pub fn set_class_name(&mut self, class_name: impl Into<String>) {
        self.class_name = class_name.into();
    }

    pub fn state(&self) -> ActivityState {
        self.state
    }

    pub fn start(&mut self) -> Result<Vec<ActivityState>, ActivityLifecycleError> {
        if self.state != ActivityState::Loaded {
            return Err(ActivityLifecycleError::StartFrom(self.state));
        }
        self.state = ActivityState::Resumed;
        Ok(vec![
            ActivityState::Created,
            ActivityState::Started,
            ActivityState::Resumed,
        ])
    }

    pub fn stop(&mut self) -> Result<Vec<ActivityState>, ActivityLifecycleError> {
        if self.state != ActivityState::Resumed {
            return Err(ActivityLifecycleError::StopFrom(self.state));
        }
        self.state = ActivityState::Destroyed;
        Ok(vec![
            ActivityState::Paused,
            ActivityState::Stopped,
            ActivityState::Destroyed,
        ])
    }

    pub fn shutdown(&mut self) -> Vec<ActivityState> {
        match self.state {
            ActivityState::Loaded => {
                self.state = ActivityState::Destroyed;
                vec![ActivityState::Destroyed]
            }
            ActivityState::Created | ActivityState::Started => {
                self.state = ActivityState::Destroyed;
                vec![ActivityState::Destroyed]
            }
            ActivityState::Resumed => self.stop().unwrap_or_default(),
            ActivityState::Paused | ActivityState::Stopped | ActivityState::Destroyed => Vec::new(),
        }
    }
}

/// Read package metadata, DEX and optional native diagnostics from the same
/// open archive, even when a new APK replaces its path after the ready event.
pub struct SessionApk {
    pub info: ApkInfo,
    pub activity: LoadedActivity,
    pub native_probe: Option<NativeProbe>,
}

impl SessionApk {
    pub fn open(path: &Path, report: bool) -> Result<Self, ActivityLoadError> {
        let mut archive = open_apk_archive(path).map_err(ActivityLoadError::Package)?;
        let manifest = read_manifest_info(&mut archive).map_err(ActivityLoadError::Package)?;
        let info = package_info(&archive, &manifest);
        let activity = load_activity(&mut archive, manifest)?;
        let native_probe = (report || NativeProbe::has_candidate(&activity.dex, &info.abis))
            .then_some(NativeProbe(archive));
        Ok(Self {
            info,
            activity,
            native_probe,
        })
    }
}

pub fn load_apk_activity(path: &Path) -> Result<LoadedActivity, ActivityLoadError> {
    let mut archive = open_apk_archive(path).map_err(ActivityLoadError::Package)?;
    let manifest = read_manifest_info(&mut archive).map_err(ActivityLoadError::Package)?;
    load_activity(&mut archive, manifest)
}

fn load_activity(
    archive: &mut ZipArchive<File>,
    manifest: ManifestInfo,
) -> Result<LoadedActivity, ActivityLoadError> {
    let class_name = manifest
        .launch_activity
        .ok_or(ActivityLoadError::LaunchActivityMissing)?;
    let descriptor = format!("L{};", class_name.replace('.', "/"));
    // Keep one index space. A debug APK can place all its app code after the library DEX.
    let mut remaining = MAX_DEX_BYTES;
    let mut index = 1;
    let dex = loop {
        let name = if index == 1 {
            "classes.dex".to_string()
        } else {
            format!("classes{index}.dex")
        };
        let Some(bytes) = read_dex(archive, &name, remaining)? else {
            return Err(if index == 1 {
                ActivityLoadError::DexMissing
            } else {
                ActivityLoadError::ActivityClassMissing(class_name)
            });
        };
        remaining -= bytes.len();
        let candidate = DexFile::parse(&bytes)
            .map_err(|error| ActivityLoadError::DexInvalid(format!("{name}: {error}")))?;
        if candidate.find_class(&descriptor).is_some() {
            break candidate;
        }
        index += 1;
    };
    let resources = read_resources(archive)?;
    let class = dex
        .find_class(&descriptor)
        .ok_or_else(|| ActivityLoadError::ActivityClassMissing(class_name.clone()))?;
    let dex_version = dex.version.clone();
    let declared_method_count = class.methods.len() as u32;
    let on_create_code_units = class
        .find_method("onCreate")
        .and_then(|method| method.code.as_ref())
        .map(|code| code.instructions.len() as u32);

    Ok(LoadedActivity {
        package_name: manifest.package_name,
        application_class: manifest
            .application_class
            .unwrap_or_else(|| "android.app.Application".into()),
        class_name,
        dex_version,
        declared_method_count,
        on_create_code_units,
        dex,
        resources,
    })
}

fn read_resources(
    archive: &mut ZipArchive<File>,
) -> Result<Option<RuntimeResources>, ActivityLoadError> {
    let bytes = {
        let mut entry = match archive.by_name("resources.arsc") {
            Ok(entry) => entry,
            Err(ZipError::FileNotFound) => return Ok(None),
            Err(ZipError::Io(_)) | Err(_) => return Err(ActivityLoadError::ResourcesUnreadable),
        };
        if entry.size() > MAX_RESOURCE_BYTES as u64 {
            return Err(ActivityLoadError::ResourcesInvalid(
                "resource table exceeds the size limit".to_string(),
            ));
        }
        let mut bytes = Vec::with_capacity(entry.size() as usize);
        entry
            .by_ref()
            .take((MAX_RESOURCE_BYTES as u64) + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| ActivityLoadError::ResourcesUnreadable)?;
        bytes
    };
    if bytes.len() > MAX_RESOURCE_BYTES {
        return Err(ActivityLoadError::ResourcesInvalid(
            "resource table exceeds the size limit".to_string(),
        ));
    }
    let table = ResourceTable::parse(&bytes)
        .map_err(|error: ResourceError| ActivityLoadError::ResourcesInvalid(error.to_string()))?;
    let mut layouts = std::collections::BTreeMap::new();
    for (resource_id, entry_name) in table.file_entries() {
        let Ok(mut layout_entry) = archive.by_name(entry_name) else {
            continue;
        };
        let mut layout_bytes = Vec::new();
        layout_entry
            .by_ref()
            .take((MAX_RESOURCE_BYTES as u64) + 1)
            .read_to_end(&mut layout_bytes)
            .map_err(|_| ActivityLoadError::ResourcesUnreadable)?;
        if layout_bytes.len() <= MAX_RESOURCE_BYTES {
            layouts.insert(resource_id, layout_bytes);
        }
    }
    Ok(Some(RuntimeResources { table, layouts }))
}

fn read_dex(
    archive: &mut ZipArchive<File>,
    name: &str,
    remaining: usize,
) -> Result<Option<Vec<u8>>, ActivityLoadError> {
    let mut dex_entry = match archive.by_name(name) {
        Ok(entry) => entry,
        Err(ZipError::FileNotFound) => return Ok(None),
        Err(ZipError::Io(_)) | Err(_) => return Err(ActivityLoadError::DexUnreadable),
    };
    if dex_entry.size() > remaining as u64 {
        return Err(ActivityLoadError::DexTooLarge);
    }
    let mut dex_bytes = Vec::with_capacity(dex_entry.size() as usize);
    dex_entry
        .by_ref()
        .take((remaining as u64) + 1)
        .read_to_end(&mut dex_bytes)
        .map_err(|_| ActivityLoadError::DexUnreadable)?;
    if dex_bytes.len() > remaining {
        return Err(ActivityLoadError::DexTooLarge);
    }
    Ok(Some(dex_bytes))
}
