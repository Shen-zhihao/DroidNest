//! Platform-independent primitives for the DroidNest runtime.
//!
//! The macOS host inspects APK packages through this crate. It does not depend
//! on AppKit, SwiftUI, or macOS window types.

mod activity;
mod apk;
mod axml;
mod compose;
mod dex;
mod interpreter;
mod layout;
mod manifest;
mod native;
mod package;
pub mod protocol;
mod resources;
mod services;
mod view;

use serde::{Deserialize, Serialize};

pub use activity::{
    ActivityLifecycle, ActivityLifecycleError, ActivityLoadError, ActivityState, LoadedActivity,
    SessionApk, load_apk_activity,
};
pub use apk::{InspectionError, inspect_apk};
pub use compose::{ComposeBridge, ComposeNodeBuilder};
pub use dex::{
    DexClass, DexCode, DexError, DexFieldReference, DexFile, DexMethod, DexMethodReference,
};
pub use interpreter::{
    ActivityExecution, ActivitySession, ApplicationFailure, InterpreterError,
    interpret_activity_on_create, interpret_activity_on_create_with_resources, launch_apk,
};
pub use layout::{LayoutError, inflate_layout};
pub use native::{NativeProbe, NativeReport};
pub use package::PackageKind;
pub use resources::{ResourceError, ResourceTable, RuntimeResources};
pub use services::{RuntimeServiceState, StorageError};
pub use view::{BasicView, LayoutDimension, LayoutParams};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApkInfo {
    pub package_name: String,
    pub version_code: Option<i64>,
    pub version_name: Option<String>,
    pub abis: Vec<String>,
    pub permissions: Vec<String>,
}
