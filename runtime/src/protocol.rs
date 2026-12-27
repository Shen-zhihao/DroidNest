use serde::{Deserialize, Serialize};

use crate::{ApkInfo, BasicView};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeErrorPayload {
    pub code: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub startup: Option<crate::ApplicationFailure>,
    #[serde(
        default,
        rename = "nativeReport",
        skip_serializing_if = "Option::is_none"
    )]
    pub native_report: Option<crate::NativeReport>,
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
    #[serde(default, rename = "requestId")]
    pub request_id: Option<String>,
    #[serde(default)]
    pub input: Option<RuntimeInputEvent>,
    #[serde(default)]
    pub clipboard: Option<RuntimeClipboardRequest>,
    #[serde(default)]
    pub storage: Option<RuntimeStorageRequest>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeInputEvent {
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_id: Option<u32>,
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub key: Option<String>,
    pub modifiers: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeAck {
    pub kind: String,
    pub handled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeClipboardRequest {
    pub operation: String,
    pub text: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeClipboardResult {
    pub operation: String,
    pub text: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeStorageRequest {
    pub operation: String,
    pub path: String,
    pub text: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeStorageResult {
    pub operation: String,
    pub path: String,
    pub text: Option<String>,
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
    #[serde(rename = "applicationClass")]
    pub application_class: String,
    pub package: ApkInfo,
    pub activity: RuntimeActivityInfo,
    #[serde(rename = "launchActivity")]
    pub launch_activity: String,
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
    #[serde(
        rename = "interpretedJniCalls",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub interpreted_jni_calls: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none", rename = "requestId")]
    pub request_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<RuntimeSessionData>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub activity: Option<RuntimeActivityState>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<BasicView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<RuntimeErrorPayload>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ack: Option<RuntimeAck>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clipboard: Option<RuntimeClipboardResult>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub storage: Option<RuntimeStorageResult>,
}

impl RuntimeSessionEvent {
    pub fn ready(data: RuntimeSessionData) -> Self {
        Self {
            interpreted_jni_calls: None,
            event: "ready".to_string(),
            request_id: None,
            data: Some(data),
            activity: None,
            view: None,
            error: None,
            ack: None,
            clipboard: None,
            storage: None,
        }
    }

    pub fn view(view: BasicView) -> Self {
        Self {
            interpreted_jni_calls: None,
            event: "view".to_string(),
            request_id: None,
            data: None,
            activity: None,
            view: Some(view),
            error: None,
            ack: None,
            clipboard: None,
            storage: None,
        }
    }

    pub fn activity_state(class_name: impl Into<String>, state: impl Into<String>) -> Self {
        Self {
            interpreted_jni_calls: None,
            event: "activity".to_string(),
            request_id: None,
            data: None,
            activity: Some(RuntimeActivityState {
                class_name: class_name.into(),
                state: state.into(),
            }),
            view: None,
            error: None,
            ack: None,
            clipboard: None,
            storage: None,
        }
    }

    pub fn stopped() -> Self {
        Self {
            interpreted_jni_calls: None,
            event: "stopped".to_string(),
            request_id: None,
            data: None,
            activity: None,
            view: None,
            error: None,
            ack: None,
            clipboard: None,
            storage: None,
        }
    }

    pub fn failure(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            interpreted_jni_calls: None,
            event: "error".to_string(),
            request_id: None,
            data: None,
            activity: None,
            view: None,
            error: Some(RuntimeErrorPayload {
                code: code.into(),
                message: message.into(),
                operation: None,
                startup: None,
                native_report: None,
            }),
            ack: None,
            clipboard: None,
            storage: None,
        }
    }

    pub fn launch_failure(error: crate::InterpreterError) -> Self {
        let mut event = Self::failure(error.code(), error.to_string());
        if let Some(payload) = &mut event.error {
            match error {
                crate::InterpreterError::Startup(failure) => payload.startup = Some(*failure),
                crate::InterpreterError::InvalidJniCall(operation)
                | crate::InterpreterError::InvalidCallArgument(operation) => {
                    payload.operation = Some(operation)
                }
                _ => {}
            }
        }
        event
    }

    pub fn input_result(
        request_id: String,
        kind: String,
        result: Result<Option<BasicView>, crate::InterpreterError>,
    ) -> Self {
        let view = match result {
            Ok(view) => view,
            Err(error) => {
                let mut event = Self::launch_failure(error);
                event.request_id = Some(request_id);
                return event;
            }
        };
        Self {
            interpreted_jni_calls: None,
            event: "ack".to_string(),
            request_id: Some(request_id),
            data: None,
            activity: None,
            error: None,
            ack: Some(RuntimeAck {
                kind,
                handled: view.is_some(),
            }),
            view,
            clipboard: None,
            storage: None,
        }
    }

    pub fn clipboard(
        request_id: impl Into<String>,
        operation: impl Into<String>,
        text: Option<String>,
    ) -> Self {
        Self {
            interpreted_jni_calls: None,
            event: "clipboard".to_string(),
            request_id: Some(request_id.into()),
            data: None,
            activity: None,
            view: None,
            error: None,
            ack: None,
            clipboard: Some(RuntimeClipboardResult {
                operation: operation.into(),
                text,
            }),
            storage: None,
        }
    }

    pub fn storage(
        request_id: impl Into<String>,
        operation: impl Into<String>,
        path: impl Into<String>,
        text: Option<String>,
    ) -> Self {
        Self {
            interpreted_jni_calls: None,
            event: "storage".to_string(),
            request_id: Some(request_id.into()),
            data: None,
            activity: None,
            view: None,
            error: None,
            ack: None,
            clipboard: None,
            storage: Some(RuntimeStorageResult {
                operation: operation.into(),
                path: path.into(),
                text,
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
                operation: None,
                startup: None,
                native_report: None,
            }),
        }
    }
}
