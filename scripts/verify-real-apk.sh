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
"$runtime_binary" inspect "$apk_path" > "$inspect_output"
printf '%s\n%s\n' '{"command":"start_activity"}' '{"command":"shutdown"}' \
  | "$runtime_binary" session "$apk_path" > "$session_output"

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

result = {
    "apk": apk_path,
    "inspection": inspect,
    "ready": ready is not None,
    "activityStates": [event["activity"]["state"] for event in activity_events if event.get("activity")],
    "viewEvent": view_events[-1] if view_events else None,
    "errors": errors,
    "stopped": any(event.get("event") == "stopped" for event in events),
}
print(json.dumps(result, ensure_ascii=False, indent=2))

if inspect.get("ok") is not True or ready is None or result["stopped"] is not True:
    raise SystemExit(1)
PY
