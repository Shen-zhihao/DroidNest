mod engine;
use engine::Network;

use std::ffi::OsString;
use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};

use droidnest_runtime::protocol::{
    RuntimeActivityInfo, RuntimeCommand, RuntimeResponse, RuntimeSessionData, RuntimeSessionEvent,
};
use droidnest_runtime::{
    ActivityLifecycle, ActivitySession, ActivityState, RuntimeServiceState, SessionApk, inspect_apk,
};

const USAGE: &str = "\
Usage: droidnest-runtime inspect <apk-path>
       droidnest-runtime session <apk-path> [--storage-root <path>] [--native-report] [--web-session | --relay-session]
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
            let network = match arguments
                .get(2..)
                .and_then(|args| args.last())
                .and_then(|flag| flag.to_str())
            {
                Some("--web-session") => Network::Web,
                Some("--relay-session") => Network::Relay,
                _ => Network::Offline,
            };
            let arguments =
                &arguments[..arguments.len() - usize::from(network != Network::Offline)];
            let (storage_root, report) = match arguments {
                [_, _] => (None, false),
                [_, _, flag] if flag == "--native-report" => (None, true),
                [_, _, flag, path] if flag == "--storage-root" => {
                    (Some(PathBuf::from(path)), false)
                }
                [_, _, flag, path, probe]
                    if flag == "--storage-root" && probe == "--native-report" =>
                {
                    (Some(PathBuf::from(path)), true)
                }
                _ => {
                    return print_response(
                        RuntimeResponse::failure(
                            "invalid_arguments",
                            "usage: droidnest-runtime session <apk-path> [--storage-root <path>] [--native-report] [--web-session | --relay-session]",
                        ),
                        2,
                    );
                }
            };
            run_session(PathBuf::from(&arguments[1]), storage_root, report, network)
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

fn run_session(
    path: PathBuf,
    storage_root: Option<PathBuf>,
    report: bool,
    network: Network,
) -> ExitCode {
    let snapshot = match engine::Snapshot::capture(&path) {
        Ok(snapshot) => snapshot,
        Err(_) => {
            return print_session_event(
                RuntimeSessionEvent::failure(
                    "engine_snapshot_failed",
                    "Cannot prepare the APK snapshot",
                ),
                1,
            );
        }
    };
    if network != Network::Offline && snapshot.is_none() {
        return print_session_event(
            RuntimeSessionEvent::failure(
                "engine_access_denied",
                "No eligible worker for this input",
            ),
            1,
        );
    }
    let source = snapshot.as_ref().map(|s| &s.archive).unwrap_or(&path);
    let SessionApk {
        info,
        activity: loaded_activity,
        mut native_probe,
    } = match SessionApk::open(source, report) {
        Ok(package) => package,
        Err(error) => {
            return print_session_event(
                RuntimeSessionEvent::failure(error.code(), error.to_string()),
                1,
            );
        }
    };
    let activity_class_name = loaded_activity.class_name.clone();
    let mut launch_failure: Option<RuntimeSessionEvent> = None;
    let mut session: Option<ActivitySession<'_>> = None;
    let mut worker: Option<engine::Worker> = None;
    let mut lifecycle = ActivityLifecycle::new(activity_class_name.clone());
    let session_data = RuntimeSessionData {
        package: info,
        application_class: loaded_activity.application_class.clone(),
        activity: RuntimeActivityInfo {
            class_name: loaded_activity.class_name.clone(),
            dex_version: loaded_activity.dex_version.clone(),
            declared_method_count: loaded_activity.declared_method_count,
            on_create_code_units: loaded_activity.on_create_code_units,
        },
        launch_activity: activity_class_name.clone(),
    };

    if print_session_event(RuntimeSessionEvent::ready(session_data), 0) != ExitCode::SUCCESS {
        return ExitCode::from(2);
    }

    let closed = Arc::new(AtomicBool::new(false));
    // An online worker must notice a closed window during DEX conversion,
    // broker startup and first-frame rendering. A rendezvous channel keeps
    // queued protocol commands ahead of EOF for batch clients.
    let mut lines: Box<dyn Iterator<Item = io::Result<String>>> = if network == Network::Offline {
        Box::new(io::stdin().lock().lines())
    } else {
        let (tx, rx) = mpsc::sync_channel(0);
        let closed = Arc::clone(&closed);
        std::thread::spawn(move || {
            for line in io::stdin().lock().lines() {
                if tx.send(line).is_err() {
                    return;
                }
            }
            closed.store(true, Ordering::Release);
        });
        Box::new(rx.into_iter())
    };
    let mut services = RuntimeServiceState::new(storage_root);
    loop {
        match lines.next().transpose() {
            Ok(None) => {
                if !stop_worker(&mut worker) {
                    return ExitCode::FAILURE;
                }
                if launch_failure.is_none() && !emit_activity_states(&mut lifecycle) {
                    return ExitCode::from(2);
                }
                return print_session_event(RuntimeSessionEvent::stopped(), 0);
            }
            Ok(Some(line)) => match serde_json::from_str::<RuntimeCommand>(line.trim()) {
                Ok(command) if command.command == "shutdown" => {
                    if !stop_worker(&mut worker) {
                        return ExitCode::FAILURE;
                    }
                    if launch_failure.is_none() && !emit_activity_states(&mut lifecycle) {
                        return ExitCode::from(2);
                    }
                    return print_session_event(RuntimeSessionEvent::stopped(), 0);
                }
                Ok(command) if command.command == "input" => {
                    match (command.request_id, command.input) {
                        (Some(request_id), Some(input)) => {
                            if let Some(running) = &mut worker {
                                let response = match running.input(&input) {
                                    Ok(frame) => {
                                        let calls = frame.as_ref().map(|p| p.calls);
                                        let mut reply = RuntimeSessionEvent::input_result(
                                            request_id,
                                            input.kind,
                                            Ok(frame.map(|p| p.view)),
                                        );
                                        reply.interpreted_jni_calls = calls;
                                        reply
                                    }
                                    Err(_) => {
                                        let mut failure = RuntimeSessionEvent::failure(
                                            "engine_input_failed",
                                            "Android frame unavailable",
                                        );
                                        failure.request_id = Some(request_id);
                                        return print_session_event(failure, 1);
                                    }
                                };
                                if print_input_event(response, &mut session) != ExitCode::SUCCESS {
                                    return ExitCode::from(2);
                                }
                                continue;
                            }
                            let result =
                                match (input.kind.as_str(), input.target_id, session.as_mut()) {
                                    ("click", Some(target), Some(running)) => running.click(target),
                                    _ => Ok(None),
                                };
                            let mut response =
                                RuntimeSessionEvent::input_result(request_id, input.kind, result);
                            if response.view.is_some() {
                                response.interpreted_jni_calls = session
                                    .as_ref()
                                    .and_then(ActivitySession::interpreted_jni_calls);
                            }
                            if print_input_event(response, &mut session) != ExitCode::SUCCESS {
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
                    if let Some(failure) = &launch_failure {
                        if print_session_event(failure.clone(), 0) != ExitCode::SUCCESS {
                            return ExitCode::from(2);
                        }
                        continue;
                    }
                    // Check before interpreting: a duplicate request must not re-run Application.
                    if lifecycle.state() != ActivityState::Loaded {
                        let error =
                            droidnest_runtime::ActivityLifecycleError::StartFrom(lifecycle.state());
                        if print_session_event(
                            RuntimeSessionEvent::failure(error.code(), error.to_string()),
                            0,
                        ) != ExitCode::SUCCESS
                        {
                            return ExitCode::from(2);
                        }
                        continue;
                    }

                    match engine::Worker::start(
                        snapshot.as_ref(),
                        &loaded_activity,
                        network,
                        &closed,
                    ) {
                        Ok(Some((running, packet))) => {
                            let states = lifecycle.start().expect("loaded activity");
                            let mut view = RuntimeSessionEvent::view(packet.view);
                            view.interpreted_jni_calls = Some(packet.calls);
                            worker = Some(running);
                            if !emit_activity_states_with_states(&lifecycle, &states[..1])
                                || print_session_event(view, 0) != ExitCode::SUCCESS
                                || !emit_activity_states_with_states(&lifecycle, &states[1..])
                            {
                                return ExitCode::from(2);
                            }
                            continue;
                        }
                        Ok(None) => {}
                        Err(_) if closed.load(Ordering::Acquire) => {
                            return print_session_event(RuntimeSessionEvent::stopped(), 0);
                        }
                        Err(_) => {
                            let event = RuntimeSessionEvent::failure(
                                "engine_startup_failed",
                                "Android worker failed",
                            );
                            launch_failure = Some(event.clone());
                            if print_session_event(event, 0) != ExitCode::SUCCESS {
                                return ExitCode::from(2);
                            }
                            continue;
                        }
                    }
                    let (running, active_activity_class, execution) =
                        match ActivitySession::start_with_probe(&loaded_activity, &mut native_probe)
                        {
                            Ok(result) => result,
                            Err(error) => {
                                let diagnostics = native_probe
                                    .take()
                                    .filter(|_| report)
                                    .and_then(|p| p.for_failure(&loaded_activity.dex, &error));
                                let mut event = RuntimeSessionEvent::launch_failure(error);
                                if let Some(payload) = &mut event.error {
                                    payload.native_report = diagnostics;
                                }
                                launch_failure = Some(event.clone());
                                if print_session_event(event, 0) != ExitCode::SUCCESS {
                                    return ExitCode::from(2);
                                }
                                continue;
                            }
                        };
                    match lifecycle.start() {
                        Ok(states) => {
                            lifecycle.set_class_name(active_activity_class);
                            let mut view = RuntimeSessionEvent::view(execution.root_view);
                            view.interpreted_jni_calls = running.interpreted_jni_calls();
                            session = Some(running);
                            if !emit_activity_states_with_states(&lifecycle, &states[..1])
                                || print_session_event(view, 0) != ExitCode::SUCCESS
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
                        if !stop_worker(&mut worker) {
                            return ExitCode::FAILURE;
                        }
                        session = None;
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

fn stop_worker(worker: &mut Option<engine::Worker>) -> bool {
    if worker
        .take()
        .is_some_and(|running| running.shutdown().is_err())
    {
        let _ = print_session_event(
            RuntimeSessionEvent::failure(
                "engine_shutdown_failed",
                "Android worker stopped unexpectedly",
            ),
            1,
        );
        let _ = print_session_event(RuntimeSessionEvent::stopped(), 1);
        return false;
    }
    true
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

// Match the host's line limit, including the terminating newline. Serialize
// before writing so a partial snapshot can never corrupt the next response.
#[derive(Default)]
struct InputLine(Vec<u8>);

impl Write for InputLine {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() >= 1_048_576 - self.0.len() {
            return Err(io::Error::other("input response too large"));
        }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn print_input_event(
    event: RuntimeSessionEvent,
    session: &mut Option<ActivitySession<'_>>,
) -> ExitCode {
    let mut line = InputLine::default();
    if serde_json::to_writer(&mut line, &event).is_err() {
        *session = None;
        let mut failure = RuntimeSessionEvent::failure(
            "response_too_large",
            "input response exceeds the line limit",
        );
        failure.request_id = event.request_id;
        return print_session_event(failure, 0);
    }
    write_event(line.0, 0)
}

fn print_session_event(event: RuntimeSessionEvent, exit_code: u8) -> ExitCode {
    match serde_json::to_vec(&event) {
        Ok(bytes) => write_event(bytes, exit_code),
        Err(_) => ExitCode::from(2),
    }
}

fn write_event(mut bytes: Vec<u8>, exit_code: u8) -> ExitCode {
    bytes.push(b'\n');
    let mut stdout = io::stdout().lock();
    if stdout
        .write_all(&bytes)
        .and_then(|_| stdout.flush())
        .is_err()
    {
        return ExitCode::from(2);
    }
    ExitCode::from(exit_code)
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
