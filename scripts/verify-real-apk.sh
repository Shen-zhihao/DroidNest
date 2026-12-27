#!/bin/zsh
set -euo pipefail

if [[ $# -ne 1 || ! -f "$1" ]]; then
  print -u2 "usage: $0 <existing-apk-path>"
  exit 2
fi

project_root="$(cd "$(dirname "$0")/.." && pwd)"
exec python3 - "$project_root" "$1" <<'PY'
import base64
import json
import struct
import zlib
import os
import pathlib
import signal
import subprocess
import sys
import tempfile


def visible_pixels(pixels):
    # Reconstruct PNG filters before comparing visible colors. Transparent
    # padding or a solid-color bitmap is not a rendered screen.
    stride = 400 * 4
    previous = bytearray(stride)
    first = None
    varied = False
    for pos in range(0, len(pixels), stride + 1):
        kind = pixels[pos]
        if kind > 4:
            return False
        row = bytearray(pixels[pos + 1:pos + 1 + stride])
        for i in range(stride):
            a = row[i - 4] if i >= 4 else 0
            b = previous[i]
            c = previous[i - 4] if i >= 4 else 0
            if kind == 4:
                p = a + b - c
                predictor = min((a, b, c), key=lambda value: abs(p - value))
            else:
                predictor = (0, a, b, (a + b) // 2)[kind]
            row[i] = (row[i] + predictor) & 255
            if i % 4 == 3 and row[i]:
                color = row[i - 3:i + 1]
                if first is None:
                    first = color
                elif color != first:
                    varied = True
        previous = row
    return varied


def valid_frame(frame):
    encoded = frame.get("png")
    if (not isinstance(encoded, str) or len(encoded) > 873816
            or (frame.get("sequence"), frame.get("width"), frame.get("height")) != (1, 400, 760)):
        return False
    try:
        data = base64.b64decode(encoded, validate=True)
    except ValueError:
        return False
    if len(data) > 655360 or not data.startswith(b"\x89PNG\r\n\x1a\n"):
        return False
    pos = 8
    compressed = bytearray()
    while pos + 12 <= len(data):
        size, tag = struct.unpack_from(">I4s", data, pos)
        end = pos + 8 + size
        if end + 4 > len(data) or zlib.crc32(data[pos + 4:end]) != struct.unpack_from(">I", data, end)[0]:
            return False
        content = data[pos + 8:end]
        if pos == 8 and (tag != b"IHDR" or content != struct.pack(">IIBBBBB", 400, 760, 8, 6, 0, 0, 0)):
            return False
        if tag == b"IDAT":
            compressed.extend(content)
        if tag == b"IEND":
            if size or end + 4 != len(data):
                return False
            inflater = zlib.decompressobj()
            expected = 760 * (400 * 4 + 1)
            try:
                pixels = inflater.decompress(compressed, expected + 1)
            except zlib.error:
                return False
            return (inflater.eof and not inflater.unused_data and len(pixels) == expected
                    and visible_pixels(pixels))
        pos = end + 4
    return False


def classify(node):
    if not isinstance(node, dict):
        return "missing", None
    kind = node.get("type")
    if kind == "frame" and valid_frame(node):
        return "rendered", None
    if kind == "diagnostic":
        return kind, node.get("firstUnsupportedOperation")
    if kind in ("scroll", "layout"):
        return classify(node.get("child"))
    if kind in ("column", "row"):
        results = [classify(child) for child in node.get("children", [])]
        for result in results:
            if result[0] == "diagnostic":
                return result
        if results and all(result[0] == "layoutOnly" for result in results):
            return "layoutOnly", None
        if any(result[0] == "rendered" for result in results):
            return "rendered", None
    if kind == "spacer":
        return "layoutOnly", None
    if kind in ("text", "button") and isinstance(node.get("text"), str) and node["text"].strip():
        return "rendered", None
    if kind == "image" and (node.get("systemName") or node.get("system_name")):
        return "rendered", None
    return "missing", None


def interrupted(signum, frame):
    raise SystemExit(128 + signum)


signal.signal(signal.SIGTERM, interrupted)
signal.signal(signal.SIGHUP, interrupted)
root, apk = sys.argv[1:]
with tempfile.TemporaryDirectory(prefix="droidnest-real-apk-") as tmp:
    directory = pathlib.Path(tmp)
    binary = os.environ.get("DROIDNEST_RUNTIME_PATH")
    if not binary:
        target = directory / "cargo-target"
        subprocess.run([
            "cargo", "build", "--release", "--locked", "--manifest-path",
            str(pathlib.Path(root) / "runtime/Cargo.toml"), "--target-dir", str(target),
        ], check=True, stdout=sys.stderr)
        binary = target / "release/droidnest-runtime"

    inspection = subprocess.run([binary, "inspect", apk], capture_output=True, text=True, timeout=60)
    inspect = json.loads(inspection.stdout)
    with subprocess.Popen(
        [binary, "session", apk, "--storage-root", directory / "storage", "--native-report"],
        stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
        env=dict(os.environ, TMPDIR=str(directory)), text=True, start_new_session=True,
    ) as session:
        try:
            output, _ = session.communicate(
                '{"command":"start_activity"}\n{"command":"shutdown"}\n', timeout=120)
        finally:
            if session.poll() is None:
                os.killpg(session.pid, signal.SIGKILL)
                session.wait()
    events = [json.loads(line) for line in output.splitlines() if line]
    ready = next((e.get("data") for e in events if e.get("event") == "ready"), None)
    data = ready or {}
    launch = data.get("launchActivity") or data.get("activity", {}).get("className")
    activities = [e["activity"] for e in events if e.get("event") == "activity"]
    names = [e.get("className") for e in activities]
    states = [e.get("state") for e in activities]
    order = [e.get("event") for e in events]
    view_event = next((e for e in events if e.get("event") == "view"), None)
    kind, operation = classify((view_event or {}).get("view"))
    errors = [e for e in events if e.get("event") == "error"]
    failure = errors[0].get("error", {}) if errors else {}
    startup = failure.get("startup")
    native_report = failure.get("nativeReport")
    if startup:
        operation = startup.get("operation")
    elif failure.get("operation"):
        operation = failure["operation"]
    elif native_report and failure.get("code") == "native_library_unsupported":
        operation = "Ljava/lang/System;->loadLibrary"
    lifecycle = (
        order == ["ready", "activity", "view"] + ["activity"] * 5 + ["stopped"]
        and states == ["created", "started", "resumed", "paused", "stopped", "destroyed"]
        and bool(names[0]) and len(set(names)) == 1
    )

result = {
    "apk": apk,
    "inspection": inspect,
    "ready": ready is not None,
    "applicationClass": data.get("applicationClass"),
    "startupFailure": startup,
    "nativeReport": native_report,
    "launchActivity": launch,
    "activeActivity": names[0] if names else None,
    "dexVersion": data.get("activity", {}).get("dexVersion"),
    "activityStates": states,
    "lifecycleComplete": lifecycle,
    "viewEvent": view_event,
    "viewKind": kind,
    "diagnosticView": view_event if kind == "diagnostic" else None,
    "renderedView": view_event if kind == "rendered" else None,
    "firstUnsupportedOperation": operation,
    "errors": errors,
    "stopped": bool(order) and order[-1] == "stopped",
    "exitCode": session.returncode,
    "cleanup": {"temporaryDirectoryRemoved": not directory.exists()},
}
print(json.dumps(result, ensure_ascii=False, indent=2))
if (inspection.returncode or session.returncode or inspect.get("ok") is not True
        or errors or not lifecycle or kind != "rendered" or not launch or directory.exists()
        or data.get("package") != inspect.get("data")):
    raise SystemExit(1)
PY
