"""Exercise the verifier against deterministic session transcripts without an APK."""

import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest


class VerifyApkTests(unittest.TestCase):
    def verify(self, view, *, changed_class=False, failed=False, startup=False):
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            apk = directory / "test.apk"
            apk.touch()
            helper = directory / "helper"
            helper.write_text(
                "#!/bin/sh\n"
                'case "$1" in\n'
                '  inspect) echo "$INSPECT" ;;\n'
                '  session) cat >/dev/null; printf "%s\\n" "$EVENTS" ;;\n'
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
            if startup:
                data["applicationClass"] = "test.App"
                error = {
                    "code": "application_startup_failed",
                    "startup": {
                        "operation": "Ljava/lang/System;->loadLibrary",
                        "cause": "native_library_unsupported",
                        "phase": "onCreate",
                    },
                }
                events = [events[0], {"event": "error", "error": error}]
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
        self.assertIsNone(report["activeActivity"])
        self.assertFalse(report["lifecycleComplete"])

    def test_empty_tree_fails_acceptance(self):
        code, report = self.verify({"type": "empty"})
        self.assertNotEqual(code, 0)
        self.assertIsNone(report["renderedView"])

    def test_spacer_only_is_a_layout_without_visible_controls(self):
        code, report = self.verify({"type": "spacer", "width": 0, "height": 4})
        self.assertEqual(code, 0)
        self.assertEqual(report["viewKind"], "layoutOnly")
        self.assertIsNone(report["renderedView"])

    def test_nested_diagnostic_keeps_the_structured_operation(self):
        diagnostic = {"type": "diagnostic", "detail": "localized", "firstUnsupportedOperation": "op"}
        code, report = self.verify({"type": "column", "children": [diagnostic]})
        self.assertEqual(code, 0)
        self.assertEqual(report["firstUnsupportedOperation"], "op")
        self.assertEqual(report["viewKind"], "diagnostic")

    def test_redirect_requires_one_consistent_active_class_and_no_errors(self):
        view = {"type": "text", "text": "Ready"}
        code, report = self.verify(view)
        self.assertEqual(code, 0)
        self.assertEqual(report["launchActivity"], "test.Main")
        self.assertEqual(report["activeActivity"], "test.Target")
        self.assertNotEqual(self.verify(view, changed_class=True)[0], 0)
        self.assertNotEqual(self.verify(view, failed=True)[0], 0)


if __name__ == "__main__":
    unittest.main()
