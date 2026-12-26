#!/bin/zsh
set -euo pipefail

if [[ $# -ne 1 ]]; then
  print -u2 "usage: $0 <apk-path>"
  exit 2
fi

project_root="$(cd "$(dirname "$0")/.." && pwd)"
apk_path="$1"
runtime_binary="$project_root/runtime/target/release/droidnest-runtime"
created_target=false
temporary_directory="$(mktemp -d -t droidnest-real-apk.XXXXXX)"

cleanup() {
  find "$temporary_directory" -depth -delete 2>/dev/null || true
  if [[ "$created_target" == true && -e "$project_root/runtime/target" ]]; then
    find "$project_root/runtime/target" -depth -delete 2>/dev/null || true
  fi
}
trap cleanup EXIT INT TERM

if [[ ! -f "$apk_path" ]]; then
  print -u2 "APK does not exist: $apk_path"
  exit 1
fi

if [[ ! -x "$runtime_binary" ]]; then
  cargo build --manifest-path "$project_root/runtime/Cargo.toml" --release
  created_target=true
fi

inspect_output="$temporary_directory/inspect.json"
session_output="$temporary_directory/session.jsonl"
storage_directory="$temporary_directory/storage"
"$runtime_binary" inspect "$apk_path" > "$inspect_output"
printf '%s\n%s\n' '{"command":"start_activity"}' '{"command":"shutdown"}' \
  | "$runtime_binary" session "$apk_path" --storage-root "$storage_directory" > "$session_output"

python3 - "$inspect_output" "$session_output" "$apk_path" <<'PY'
import json
import pathlib
import sys

inspect_path, session_path, apk_path = sys.argv[1:]
inspect = json.loads(pathlib.Path(inspect_path).read_text())
events = [json.loads(line) for line in pathlib.Path(session_path).read_text().splitlines() if line]
ready = next((event for event in events if event.get("event") == "ready"), None)
activity_events = [event for event in events if event.get("event") == "activity"]
view_events = [event for event in events if event.get("event") == "view"]
errors = [event for event in events if event.get("event") == "error"]
view_event = view_events[-1] if view_events else None
view = view_event.get("view") if view_event else None
is_diagnostic = isinstance(view, dict) and view.get("type") == "diagnostic"

first_unsupported_operation = None
if is_diagnostic:
    detail = view.get("detail", "")
    if "Compose Runtime 桥接停在 " in detail:
        first_unsupported_operation = detail.split("Compose Runtime 桥接停在 ", 1)[1].split("。", 1)[0]
    elif "最近调用 " in detail:
        first_unsupported_operation = detail.split("最近调用 ", 1)[1].split("、", 1)[0].rstrip("。")

result = {
    "apk": apk_path,
    "inspection": inspect,
    "ready": ready is not None,
    "activityStates": [event["activity"]["state"] for event in activity_events if event.get("activity")],
    "viewEvent": view_event,
    "viewKind": "diagnostic" if is_diagnostic else ("rendered" if view is not None else "missing"),
    "diagnosticView": view_event if is_diagnostic else None,
    "renderedView": view_event if view is not None and not is_diagnostic else None,
    "firstUnsupportedOperation": first_unsupported_operation,
    "errors": errors,
    "stopped": any(event.get("event") == "stopped" for event in events),
}
print(json.dumps(result, ensure_ascii=False, indent=2))

if errors:
    raise SystemExit("runtime emitted error events")
if inspect.get("ok") is not True or ready is None or result["stopped"] is not True:
    raise SystemExit("runtime session did not complete the required handshake")
if view is None:
    raise SystemExit("runtime session did not emit a View event")
PY
