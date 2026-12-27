"""Exercise the verifier against deterministic session transcripts without an APK."""

import base64
import json
import struct
import zlib
import os
from pathlib import Path
import subprocess
import tempfile
import unittest


class VerifyApkTests(unittest.TestCase):
    def verify(self, view, *, changed_class=False, failed=False, startup=False, activity_native=False, jni_error=False):
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            apk = directory / "test.apk"
            apk.touch()
            helper = directory / "helper"
            helper.write_text(
                "#!/bin/sh\n"
                'case "$1" in\n'
                '  inspect) echo "$INSPECT" ;;\n'
                '  session) test "$5" = "--native-report" || exit 19; cat >/dev/null; printf "%s\\n" "$EVENTS" ;;\n'
                "esac\n"
            )
            helper.chmod(0o700)
            package = {"packageName": "test.app"}
            data = {"launchActivity": "test.Main", "package": package}
            events = [{"event": "ready", "data": data}]
            for state in ["created", "started", "resumed", "paused", "stopped", "destroyed"]:
                name = "test.Other" if changed_class and state == "started" else "test.Target"
                events.append({"event": "activity", "activity": {"className": name, "state": state}})
                if state == "created":
                    events.append({"event": "view", "view": view})
            if failed:
                events.append({"event": "error", "error": {"code": "execution_limit"}})
            if startup or activity_native:
                data["applicationClass"] = "test.App"
                error = {
                    "code": "application_startup_failed",
                    "nativeReport": {
                        "library": "demo",
                        "status": "not_packaged",
                        "variants": [],
                    },
                    "startup": {
                        "operation": "Ljava/lang/System;->loadLibrary",
                        "cause": "native_library_unsupported",
                        "phase": "onCreate",
                    },
                }
                if activity_native:
                    del error["startup"]
                    error["code"] = "native_library_unsupported"
                events = [events[0], {"event": "error", "error": error}]
            if jni_error:
                events = [events[0], {"event": "error", "error": {
                    "code": "invalid_jni_call", "operation": "Ltest/Main;->prefix"
                }}]
            events.append({"event": "stopped"})
            result = subprocess.run(
                [Path(__file__).with_name("verify-real-apk.sh").resolve(), apk],
                env=dict(
                    os.environ,
                    TMPDIR=tmp,
                    DROIDNEST_RUNTIME_PATH=str(helper),
                    INSPECT=json.dumps({"ok": True, "data": package}),
                    EVENTS="\n".join(map(json.dumps, events)),
                ),
                text=True,
                capture_output=True,
                timeout=10,
            )
            self.assertEqual(set(directory.iterdir()), {helper, apk})
            report = json.loads(result.stdout)
            self.assertTrue(report["cleanup"]["temporaryDirectoryRemoved"])
            return result.returncode, report

    def test_startup_error_keeps_the_original_operation_without_activity_events(self):
        code, report = self.verify(None, startup=True)
        self.assertNotEqual(code, 0)
        self.assertEqual(report["applicationClass"], "test.App")
        self.assertEqual(report["startupFailure"]["phase"], "onCreate")
        self.assertEqual(report["firstUnsupportedOperation"], "Ljava/lang/System;->loadLibrary")
        self.assertEqual(report["nativeReport"]["status"], "not_packaged")
        self.assertEqual(report["nativeReport"]["library"], "demo")
        self.assertIsNone(report["activeActivity"])
        self.assertFalse(report["lifecycleComplete"])

    def test_activity_native_failure_records_report_without_inventing_startup(self):
        code, report = self.verify(None, activity_native=True)
        self.assertEqual(code, 1)
        self.assertIsNone(report["startupFailure"])
        self.assertEqual(report["nativeReport"]["status"], "not_packaged")
        self.assertEqual(report["firstUnsupportedOperation"], "Ljava/lang/System;->loadLibrary")

    def test_invalid_string_range_identifies_the_guest_method(self):
        code, report = self.verify(None, jni_error=True)
        self.assertEqual(code, 1)
        self.assertEqual(report["firstUnsupportedOperation"], "Ltest/Main;->prefix")
        self.assertIsNone(report["viewEvent"])

    def test_empty_tree_fails_acceptance(self):
        code, report = self.verify({"type": "empty"})
        self.assertNotEqual(code, 0)
        self.assertIsNone(report["renderedView"])

    def test_spacer_only_is_a_layout_without_visible_controls(self):
        code, report = self.verify({"type": "spacer", "width": 0, "height": 4})
        self.assertEqual(code, 1)
        self.assertEqual(report["viewKind"], "layoutOnly")
        self.assertIsNone(report["renderedView"])

    def test_nested_diagnostic_keeps_the_structured_operation(self):
        diagnostic = {"type": "diagnostic", "detail": "localized", "firstUnsupportedOperation": "op"}
        code, report = self.verify({"type": "column", "children": [diagnostic]})
        self.assertEqual(code, 1)
        self.assertEqual(report["firstUnsupportedOperation"], "op")
        self.assertEqual(report["viewKind"], "diagnostic")

    def test_blank_text_and_nested_diagnostic_fail_acceptance(self):
        blank = {"type": "text", "text": "   "}
        self.assertEqual(self.verify(blank)[0], 1)
        tree = {"type": "row", "children": [
            {"type": "text", "text": "App"},
            {"type": "scroll", "child": {"type": "diagnostic", "detail": "blocked"}},
        ]}
        self.assertEqual(self.verify(tree)[0], 1)

    def test_invalid_frame_payload_fails_acceptance(self):
        def chunk(tag, data):
            return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data))

        header = struct.pack(">IIBBBBB", 400, 760, 8, 6, 0, 0, 0)
        raw = b"".join(b"\0" + bytes([index % 256, 113, 150, 255]) * 400 for index in range(760))
        png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b"")
        view = {"type": "frame", "sequence": 1, "width": 400, "height": 760,
                "png": base64.b64encode(png).decode()}
        self.assertEqual(self.verify(view)[0], 0)
        self.assertEqual(self.verify(dict(view, width=90000))[0], 1)
        self.assertEqual(self.verify(dict(view, png="invalid"))[0], 1)
        self.assertEqual(self.verify(dict(view, png=view["png"][:-8]))[0], 1)
        self.assertEqual(self.verify(dict(view, sequence=2))[0], 1)
        for pixel in [b"\xff" * 4, b"\0" * 4]:
            blank = (b"\0" + pixel * 400) * 760
            white = png[:33] + chunk(b"IDAT", zlib.compress(blank)) + chunk(b"IEND", b"")
            self.assertEqual(self.verify(dict(view, png=base64.b64encode(white).decode()))[0], 1)

    def test_redirect_requires_one_consistent_active_class_and_no_errors(self):
        view = {"type": "text", "text": "Ready"}
        code, report = self.verify(view)
        self.assertEqual(code, 0)
        self.assertEqual(report["launchActivity"], "test.Main")
        self.assertEqual(report["activeActivity"], "test.Target")
        self.assertIsNone(report["nativeReport"])
        self.assertNotEqual(self.verify(view, changed_class=True)[0], 0)
        self.assertNotEqual(self.verify(view, failed=True)[0], 0)


if __name__ == "__main__":
    unittest.main()
