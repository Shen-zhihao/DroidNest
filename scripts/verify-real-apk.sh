#!/bin/zsh
set -euo pipefail

if [[ $# -ne 1 ]]; then
  print -u2 "usage: $0 <apk-path>"
  exit 2
fi

project_root="$(cd "$(dirname "$0")/.." && pwd)"
apk_path="$1"
runtime_binary="$project_root/runtime/target/release/droidnest-runtime"
temporary_directory="$(mktemp -d -t droidnest-real-apk.XXXXXX)"
build_target_directory="$temporary_directory/cargo-target"
result_output="$(mktemp -t droidnest-real-apk-result.XXXXXX)"

cleanup() {
  find "$temporary_directory" -depth -delete 2>/dev/null || true
}

finalize() {
  cleanup
  find "$result_output" -depth -delete 2>/dev/null || true
}
trap finalize EXIT INT TERM

if [[ ! -f "$apk_path" ]]; then
  print -u2 "APK does not exist: $apk_path"
  exit 1
fi

if [[ ! -x "$runtime_binary" ]]; then
  CARGO_TARGET_DIR="$build_target_directory" \
    cargo build --manifest-path "$project_root/runtime/Cargo.toml" --release
  runtime_binary="$build_target_directory/release/droidnest-runtime"
fi

inspect_output="$temporary_directory/inspect.json"
session_output="$temporary_directory/session.jsonl"
storage_directory="$temporary_directory/storage"
"$runtime_binary" inspect "$apk_path" > "$inspect_output"
printf '%s\n%s\n' '{"command":"start_activity"}' '{"command":"shutdown"}' \
  | "$runtime_binary" session "$apk_path" --storage-root "$storage_directory" > "$session_output"

python3 - "$inspect_output" "$session_output" "$apk_path" "$result_output" <<'PY'
import json
import pathlib
import sys

inspect_path, session_path, apk_path, result_path = sys.argv[1:]
inspect = json.loads(pathlib.Path(inspect_path).read_text())
events = [json.loads(line) for line in pathlib.Path(session_path).read_text().splitlines() if line]
ready = next((event for event in events if event.get("event") == "ready"), None)
activity_events = [event for event in events if event.get("event") == "activity"]
view_events = [event for event in events if event.get("event") == "view"]
errors = [event for event in events if event.get("event") == "error"]
activity_states = [event["activity"]["state"] for event in activity_events if event.get("activity")]
expected_activity_states = ["created", "started", "resumed", "paused", "stopped", "destroyed"]
view_event = view_events[-1] if view_events else None
view = view_event.get("view") if view_event else None
is_diagnostic = isinstance(view, dict) and view.get("type") == "diagnostic"

first_unsupported_operation = None
if is_diagnostic:
    first_unsupported_operation = view.get("firstUnsupportedOperation")
    detail = view.get("detail", "")
    if first_unsupported_operation is None and "Compose Runtime 桥接停在 " in detail:
        first_unsupported_operation = detail.split("Compose Runtime 桥接停在 ", 1)[1].split("。", 1)[0]
    elif first_unsupported_operation is None and "最近调用 " in detail:
        first_unsupported_operation = detail.split("最近调用 ", 1)[1].split("、", 1)[0].rstrip("。")

result = {
    "apk": apk_path,
    "inspection": inspect,
    "ready": ready is not None,
    "activityStates": activity_states,
    "lifecycleComplete": activity_states == expected_activity_states,
    "viewEvent": view_event,
    "viewKind": "diagnostic" if is_diagnostic else ("rendered" if view is not None else "missing"),
    "diagnosticView": view_event if is_diagnostic else None,
    "renderedView": view_event if view is not None and not is_diagnostic else None,
    "firstUnsupportedOperation": first_unsupported_operation,
    "errors": errors,
    "stopped": any(event.get("event") == "stopped" for event in events),
}
if errors:
    raise SystemExit("runtime emitted error events")
if inspect.get("ok") is not True or ready is None or result["stopped"] is not True:
    raise SystemExit("runtime session did not complete the required handshake")
if result["lifecycleComplete"] is not True:
    raise SystemExit("runtime session lifecycle did not complete in order")
if view is None:
    raise SystemExit("runtime session did not emit a View event")
pathlib.Path(result_path).write_text(json.dumps(result, ensure_ascii=False, indent=2))
PY

cleanup
python3 - "$result_output" "$temporary_directory" <<'PY'
import json
import pathlib
import sys

result_path, temporary_directory = sys.argv[1:]
result = json.loads(pathlib.Path(result_path).read_text())
result["cleanup"] = {
    "temporaryDirectoryRemoved": not pathlib.Path(temporary_directory).exists(),
}
print(json.dumps(result, ensure_ascii=False, indent=2))
if result["cleanup"]["temporaryDirectoryRemoved"] is not True:
    raise SystemExit("temporary verification directory was not removed")
PY
