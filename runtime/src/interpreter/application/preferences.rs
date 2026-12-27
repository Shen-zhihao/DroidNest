// Android's in-memory preference view is scoped to the launch. No host
// preferences or files are read. The durable commit API is not implemented.
use std::collections::BTreeMap;

use super::{BridgeResult, InterpreterError, RegisterValue, STRING};
use RegisterValue::{Int, String as Text};

pub(super) const FILE: &str = "Landroid/content/SharedPreferences;";
const EDITOR: &str = "Landroid/content/SharedPreferences$Editor;";

#[derive(Clone)]
enum Value {
    Text(std::sync::Arc<str>),
    Integer(i32),
    Boolean(bool),
}

struct Edit {
    file: String,
    clear: bool,
    changes: BTreeMap<String, Option<Value>>,
}

#[derive(Default)]
pub(super) struct Preferences {
    files: BTreeMap<String, BTreeMap<String, Value>>,
    edits: Vec<Edit>,
}

impl Preferences {
    pub(super) fn invoke(
        &mut self,
        owner: &str,
        name: &str,
        params: &[String],
        result: &str,
        args: &[RegisterValue],
    ) -> Option<BridgeResult> {
        match args {
            [RegisterValue::Preferences(file), rest @ ..] if owner == FILE => {
                let get = |key: &str| self.files.get(file).and_then(|items| items.get(key));
                let value = match (name, rest, result) {
                    ("edit", [], EDITOR) if params.is_empty() => {
                        self.edits.push(Edit {
                            file: file.clone(),
                            clear: false,
                            changes: BTreeMap::new(),
                        });
                        RegisterValue::PreferenceEditor(self.edits.len() - 1)
                    }
                    ("contains", [Text(key)], "Z") if params == [STRING] => {
                        Int(i32::from(get(key).is_some()))
                    }
                    ("getString", [Text(key), default @ (Text(_) | Int(0))], STRING)
                        if params == [STRING, STRING] =>
                    {
                        match get(key) {
                            None => default.clone(),
                            Some(Value::Text(s)) => Text(s.clone()),
                            _ => return Some(Err(InterpreterError::InvalidOperand)),
                        }
                    }
                    ("getInt", [Text(key), Int(default)], "I") if params == [STRING, "I"] => {
                        match get(key) {
                            None => Int(*default),
                            Some(Value::Integer(n)) => Int(*n),
                            _ => return Some(Err(InterpreterError::InvalidOperand)),
                        }
                    }
                    ("getBoolean", [Text(key), Int(default)], "Z") if params == [STRING, "Z"] => {
                        match get(key) {
                            None => Int(*default),
                            Some(Value::Boolean(b)) => Int(i32::from(*b)),
                            _ => return Some(Err(InterpreterError::InvalidOperand)),
                        }
                    }
                    _ => return None,
                };
                Some(Ok(Some(value)))
            }
            [editor @ RegisterValue::PreferenceEditor(idx), rest @ ..] if owner == EDITOR => {
                let pending = self.edits.get_mut(*idx)?;
                if name == "apply" && params.is_empty() && result == "V" {
                    let file = self.files.entry(pending.file.clone()).or_default();
                    if std::mem::take(&mut pending.clear) {
                        file.clear();
                    }
                    for (key, value) in std::mem::take(&mut pending.changes) {
                        if let Some(value) = value {
                            file.insert(key, value);
                        } else {
                            file.remove(&key);
                        }
                    }
                    return Some(Ok(None));
                }
                if result != EDITOR {
                    return None;
                }
                let (key, value) = match (name, rest) {
                    ("putString", [Text(key), Text(s)]) if params == [STRING, STRING] => {
                        (key, Some(Value::Text(s.clone())))
                    }
                    ("putString", [Text(key), Int(0)]) if params == [STRING, STRING] => (key, None),
                    ("putInt", [Text(key), Int(n)]) if params == [STRING, "I"] => {
                        (key, Some(Value::Integer(*n)))
                    }
                    ("putBoolean", [Text(key), Int(b)]) if params == [STRING, "Z"] => {
                        (key, Some(Value::Boolean(*b != 0)))
                    }
                    ("remove", [Text(key)]) if params == [STRING] => (key, None),
                    ("clear", []) if params.is_empty() => {
                        pending.clear = true;
                        return Some(Ok(Some(editor.clone())));
                    }
                    _ => return None,
                };
                pending.changes.insert(key.to_string(), value);
                Some(Ok(Some(editor.clone())))
            }
            _ => None,
        }
    }
}
