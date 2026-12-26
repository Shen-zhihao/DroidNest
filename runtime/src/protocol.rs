use serde::{Deserialize, Serialize};

use crate::{ApkInfo, BasicView};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeErrorPayload {
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeResponse {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<ApkInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<RuntimeErrorPayload>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeCommand {
    pub command: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeActivityInfo {
    pub class_name: String,
    pub dex_version: String,
    pub declared_method_count: u32,
    pub on_create_code_units: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeSessionData {
    pub package: ApkInfo,
    pub activity: RuntimeActivityInfo,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeActivityState {
    pub class_name: String,
    pub state: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeSessionEvent {
    pub event: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<RuntimeSessionData>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub activity: Option<RuntimeActivityState>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<BasicView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<RuntimeErrorPayload>,
}

impl RuntimeSessionEvent {
    pub fn ready(data: RuntimeSessionData) -> Self {
        Self {
            event: "ready".to_string(),
            data: Some(data),
            activity: None,
            view: None,
            error: None,
        }
    }

    pub fn view(view: BasicView) -> Self {
        Self {
            event: "view".to_string(),
            data: None,
            activity: None,
            view: Some(view),
            error: None,
        }
    }

    pub fn activity_state(class_name: impl Into<String>, state: impl Into<String>) -> Self {
        Self {
            event: "activity".to_string(),
            data: None,
            activity: Some(RuntimeActivityState {
                class_name: class_name.into(),
                state: state.into(),
            }),
            view: None,
            error: None,
        }
    }

    pub fn stopped() -> Self {
        Self {
            event: "stopped".to_string(),
            data: None,
            activity: None,
            view: None,
            error: None,
        }
    }

    pub fn failure(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            event: "error".to_string(),
            data: None,
            activity: None,
            view: None,
            error: Some(RuntimeErrorPayload {
                code: code.into(),
                message: message.into(),
            }),
        }
    }
}

impl RuntimeResponse {
    pub fn success(data: ApkInfo) -> Self {
        Self {
            ok: true,
            data: Some(data),
            error: None,
        }
    }

    pub fn failure(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            ok: false,
            data: None,
            error: Some(RuntimeErrorPayload {
                code: code.into(),
                message: message.into(),
            }),
        }
    }
}
