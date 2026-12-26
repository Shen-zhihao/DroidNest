use std::ffi::OsString;
use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use droidnest_runtime::protocol::{
    RuntimeActivityInfo, RuntimeCommand, RuntimeResponse, RuntimeSessionData, RuntimeSessionEvent,
};
use droidnest_runtime::{
    ActivityLifecycle, ActivityState, RuntimeServiceState, inspect_apk,
    interpret_activity_on_create_with_resources, load_apk_activity,
};

const USAGE: &str = "\
Usage: droidnest-runtime inspect <apk-path>
       droidnest-runtime session <apk-path> [--storage-root <path>]
       droidnest-runtime --help
       droidnest-runtime --version
";

fn main() -> ExitCode {
    let arguments: Vec<OsString> = std::env::args_os().skip(1).collect();
    match arguments.first().and_then(|argument| argument.to_str()) {
        Some("-h") | Some("--help") if arguments.len() == 1 => {
            print!("{USAGE}");
            ExitCode::SUCCESS
        }
        Some("-V") | Some("--version") if arguments.len() == 1 => {
            println!("droidnest-runtime {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Some("inspect") => {
            if arguments.len() != 2 {
                return print_response(
                    RuntimeResponse::failure(
                        "invalid_arguments",
                        "usage: droidnest-runtime inspect <apk-path>",
                    ),
                    2,
                );
            }
            let path = PathBuf::from(&arguments[1]);
            match inspect_apk(&path) {
                Ok(info) => print_response(RuntimeResponse::success(info), 0),
                Err(error) => {
                    print_response(RuntimeResponse::failure(error.code(), error.to_string()), 1)
                }
            }
        }
        Some("session") => {
            let storage_root = match arguments.as_slice() {
                [_, _, flag, path] if flag == "--storage-root" => Some(PathBuf::from(path)),
                [_, _] => None,
                _ => {
                    return print_response(
                        RuntimeResponse::failure(
                            "invalid_arguments",
                            "usage: droidnest-runtime session <apk-path> [--storage-root <path>]",
                        ),
                        2,
                    );
                }
            };
            if arguments.len() < 2 {
                return print_response(
                    RuntimeResponse::failure(
                        "invalid_arguments",
                        "usage: droidnest-runtime session <apk-path> [--storage-root <path>]",
                    ),
                    2,
                );
            }
            run_session(PathBuf::from(&arguments[1]), storage_root)
        }
        _ => print_response(
            RuntimeResponse::failure(
                "invalid_arguments",
                "usage: droidnest-runtime inspect <apk-path>",
            ),
            2,
        ),
    }
}

fn run_session(path: PathBuf, storage_root: Option<PathBuf>) -> ExitCode {
    let info = match inspect_apk(&path) {
        Ok(info) => info,
        Err(error) => {
            return print_session_event(
                RuntimeSessionEvent::failure(error.code(), error.to_string()),
                1,
            );
        }
    };
    let loaded_activity = match load_apk_activity(&path) {
        Ok(activity) => activity,
        Err(error) => {
            return print_session_event(
                RuntimeSessionEvent::failure(error.code(), error.to_string()),
                1,
            );
        }
    };
    let activity_class_name = loaded_activity.class_name.clone();
    let activity_dex = loaded_activity.dex;
    let activity_resources = loaded_activity.resources;
    let mut lifecycle = ActivityLifecycle::new(activity_class_name.clone());
    let session_data = RuntimeSessionData {
        package: info,
        activity: RuntimeActivityInfo {
            class_name: loaded_activity.class_name,
            dex_version: loaded_activity.dex_version,
            declared_method_count: loaded_activity.declared_method_count,
            on_create_code_units: loaded_activity.on_create_code_units,
        },
        launch_activity: activity_class_name.clone(),
    };

    if print_session_event(RuntimeSessionEvent::ready(session_data), 0) != ExitCode::SUCCESS {
        return ExitCode::from(2);
    }

    let stdin = io::stdin();
    let mut input = stdin.lock();
    let mut line = String::new();
    let mut services = RuntimeServiceState::new(storage_root);
    loop {
        line.clear();
        match input.read_line(&mut line) {
            Ok(0) => {
                if !emit_activity_states(&mut lifecycle) {
                    return ExitCode::from(2);
                }
                return print_session_event(RuntimeSessionEvent::stopped(), 0);
            }
            Ok(_) => match serde_json::from_str::<RuntimeCommand>(line.trim()) {
                Ok(command) if command.command == "shutdown" => {
                    if !emit_activity_states(&mut lifecycle) {
                        return ExitCode::from(2);
                    }
                    return print_session_event(RuntimeSessionEvent::stopped(), 0);
                }
                Ok(command) if command.command == "input" => {
                    match (command.request_id, command.input) {
                        (Some(request_id), Some(input)) => {
                            if print_session_event(
                                RuntimeSessionEvent::ack(request_id, input.kind),
                                0,
                            ) != ExitCode::SUCCESS
                            {
                                return ExitCode::from(2);
                            }
                        }
                        _ => {
                            if print_session_event(
                                RuntimeSessionEvent::failure(
                                    "invalid_input",
                                    "input command requires requestId and input",
                                ),
                                0,
                            ) != ExitCode::SUCCESS
                            {
                                return ExitCode::from(2);
                            }
                        }
                    }
                }
                Ok(command) if command.command == "clipboard" => {
                    match (command.request_id, command.clipboard) {
                        (Some(request_id), Some(clipboard)) => match clipboard.operation.as_str() {
                            "write" => match clipboard.text {
                                Some(text) => {
                                    services.write_clipboard(text.clone());
                                    if print_session_event(
                                        RuntimeSessionEvent::clipboard(
                                            request_id,
                                            "write",
                                            Some(text),
                                        ),
                                        0,
                                    ) != ExitCode::SUCCESS
                                    {
                                        return ExitCode::from(2);
                                    }
                                }
                                None => {
                                    if print_session_event(
                                        RuntimeSessionEvent::failure(
                                            "invalid_clipboard_request",
                                            "clipboard write requires text",
                                        ),
                                        0,
                                    ) != ExitCode::SUCCESS
                                    {
                                        return ExitCode::from(2);
                                    }
                                }
                            },
                            "read" => {
                                if print_session_event(
                                    RuntimeSessionEvent::clipboard(
                                        request_id,
                                        "read",
                                        services.read_clipboard(),
                                    ),
                                    0,
                                ) != ExitCode::SUCCESS
                                {
                                    return ExitCode::from(2);
                                }
                            }
                            _ => {
                                if print_session_event(
                                    RuntimeSessionEvent::failure(
                                        "invalid_clipboard_operation",
                                        "clipboard operation must be read or write",
                                    ),
                                    0,
                                ) != ExitCode::SUCCESS
                                {
                                    return ExitCode::from(2);
                                }
                            }
                        },
                        _ => {
                            if print_session_event(
                                RuntimeSessionEvent::failure(
                                    "invalid_clipboard_request",
                                    "clipboard command requires requestId and clipboard",
                                ),
                                0,
                            ) != ExitCode::SUCCESS
                            {
                                return ExitCode::from(2);
                            }
                        }
                    }
                }
                Ok(command) if command.command == "storage" => {
                    match (command.request_id, command.storage) {
                        (Some(request_id), Some(storage)) => {
                            let operation = storage.operation.clone();
                            let path = storage.path.clone();
                            let result = match storage.operation.as_str() {
                                "read" => services.read_storage(&storage.path),
                                "write" => services
                                    .write_storage(&storage.path, storage.text.as_deref())
                                    .map(|()| None),
                                "delete" => services.delete_storage(&storage.path).map(|()| None),
                                _ => Err(droidnest_runtime::StorageError::InvalidRequest),
                            };
                            match result {
                                Ok(text) => {
                                    if print_session_event(
                                        RuntimeSessionEvent::storage(
                                            request_id, operation, path, text,
                                        ),
                                        0,
                                    ) != ExitCode::SUCCESS
                                    {
                                        return ExitCode::from(2);
                                    }
                                }
                                Err(error) => {
                                    if print_session_event(
                                        RuntimeSessionEvent::failure(
                                            error.code(),
                                            error.to_string(),
                                        ),
                                        0,
                                    ) != ExitCode::SUCCESS
                                    {
                                        return ExitCode::from(2);
                                    }
                                }
                            }
                        }
                        _ => {
                            if print_session_event(
                                RuntimeSessionEvent::failure(
                                    "invalid_storage_request",
                                    "storage command requires requestId and storage",
                                ),
                                0,
                            ) != ExitCode::SUCCESS
                            {
                                return ExitCode::from(2);
                            }
                        }
                    }
                }
                Ok(command) if command.command == "start_activity" => {
                    let mut active_activity_class = activity_class_name.clone();
                    let mut execution = match interpret_activity_on_create_with_resources(
                        &activity_dex,
                        &active_activity_class,
                        activity_resources.as_ref(),
                    ) {
                        Ok(execution) => execution,
                        Err(error) => {
                            if print_session_event(
                                RuntimeSessionEvent::failure(error.code(), error.to_string()),
                                0,
                            ) != ExitCode::SUCCESS
                            {
                                return ExitCode::from(2);
                            }
                            continue;
                        }
                    };
                    let mut redirect_failed = false;
                    for _ in 0..4 {
                        let Some(next_activity_class) = execution.next_activity_class.clone()
                        else {
                            break;
                        };
                        if next_activity_class == active_activity_class {
                            break;
                        }
                        active_activity_class = next_activity_class;
                        execution = match interpret_activity_on_create_with_resources(
                            &activity_dex,
                            &active_activity_class,
                            activity_resources.as_ref(),
                        ) {
                            Ok(execution) => execution,
                            Err(error) => {
                                if print_session_event(
                                    RuntimeSessionEvent::failure(error.code(), error.to_string()),
                                    0,
                                ) != ExitCode::SUCCESS
                                {
                                    return ExitCode::from(2);
                                }
                                redirect_failed = true;
                                break;
                            }
                        };
                    }
                    if redirect_failed {
                        continue;
                    }
                    match lifecycle.start() {
                        Ok(states) => {
                            lifecycle.set_class_name(active_activity_class);
                            if !emit_activity_states_with_states(&lifecycle, &states[..1])
                                || print_session_event(
                                    RuntimeSessionEvent::view(execution.root_view),
                                    0,
                                ) != ExitCode::SUCCESS
                                || !emit_activity_states_with_states(&lifecycle, &states[1..])
                            {
                                return ExitCode::from(2);
                            }
                        }
                        Err(error) => {
                            if print_session_event(
                                RuntimeSessionEvent::failure(error.code(), error.to_string()),
                                0,
                            ) != ExitCode::SUCCESS
                            {
                                return ExitCode::from(2);
                            }
                        }
                    }
                }
                Ok(command) if command.command == "stop_activity" => match lifecycle.stop() {
                    Ok(states) => {
                        if !emit_activity_states_with_states(&lifecycle, &states) {
                            return ExitCode::from(2);
                        }
                    }
                    Err(error) => {
                        if print_session_event(
                            RuntimeSessionEvent::failure(error.code(), error.to_string()),
                            0,
                        ) != ExitCode::SUCCESS
                        {
                            return ExitCode::from(2);
                        }
                    }
                },
                Ok(_) => {
                    if print_session_event(
                        RuntimeSessionEvent::failure(
                            "unsupported_command",
                            "supported commands are start_activity, stop_activity, and shutdown",
                        ),
                        0,
                    ) != ExitCode::SUCCESS
                    {
                        return ExitCode::from(2);
                    }
                }
                Err(_) => {
                    if print_session_event(
                        RuntimeSessionEvent::failure(
                            "invalid_request",
                            "session command is not valid JSON",
                        ),
                        0,
                    ) != ExitCode::SUCCESS
                    {
                        return ExitCode::from(2);
                    }
                }
            },
            Err(_) => {
                return print_session_event(
                    RuntimeSessionEvent::failure("input_error", "session input could not be read"),
                    1,
                );
            }
        }
    }
}

fn emit_activity_states(lifecycle: &mut ActivityLifecycle) -> bool {
    let states = lifecycle.shutdown();
    emit_activity_states_with_states(lifecycle, &states)
}

fn emit_activity_states_with_states(
    lifecycle: &ActivityLifecycle,
    states: &[ActivityState],
) -> bool {
    for state in states {
        if print_session_event(
            RuntimeSessionEvent::activity_state(lifecycle.class_name(), state.as_str()),
            0,
        ) != ExitCode::SUCCESS
        {
            return false;
        }
    }
    true
}

fn print_session_event(event: RuntimeSessionEvent, exit_code: u8) -> ExitCode {
    match serde_json::to_string(&event) {
        Ok(json) => {
            let mut stdout = io::stdout().lock();
            if writeln!(stdout, "{json}")
                .and_then(|_| stdout.flush())
                .is_err()
            {
                return ExitCode::from(2);
            }
            ExitCode::from(exit_code)
        }
        Err(_) => ExitCode::from(2),
    }
}

fn print_response(response: RuntimeResponse, exit_code: u8) -> ExitCode {
    match serde_json::to_string(&response) {
        Ok(json) => {
            let mut stdout = io::stdout().lock();
            if writeln!(stdout, "{json}").is_err() {
                return ExitCode::from(2);
            }
            ExitCode::from(exit_code)
        }
        Err(_) => {
            println!(
                "{{\"ok\":false,\"error\":{{\"code\":\"internal_error\",\"message\":\"failed to encode response\"}}}}"
            );
            ExitCode::from(2)
        }
    }
}
