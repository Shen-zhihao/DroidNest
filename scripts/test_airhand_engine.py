"""Opt-in check for a packaged offline engine and the original Airhand APK."""
import base64
import json
import os
from pathlib import Path
import subprocess
import shutil
import tempfile
import unittest


@unittest.skipUnless(os.environ.get("DROIDNEST_ENGINE_RUNTIME") and os.environ.get("DROIDNEST_AIRHAND_APK"),
                     "requires an engine build and the original Airhand 1.0.3")
class EngineAcceptance(unittest.TestCase):
    def test_web_permission_is_not_available_to_other_archives(self):
        with tempfile.TemporaryDirectory() as temp:
            modified = Path(temp) / "modified.apk"
            shutil.copyfile(os.environ["DROIDNEST_AIRHAND_APK"], modified)
            with modified.open("ab") as out:
                out.write(b"X")
            output = subprocess.run([os.environ["DROIDNEST_ENGINE_RUNTIME"], "session", str(modified),
                                     "--web-session"], input="", text=True, capture_output=True, timeout=5)
            self.assertNotEqual(output.returncode, 0)
            self.assertEqual(json.loads(output.stdout)["error"]["code"], "engine_access_denied")

    def test_ready_owns_the_archive(self):
        with tempfile.TemporaryDirectory() as temp:
            source = Path(temp) / "open.apk"
            shutil.copyfile(os.environ["DROIDNEST_AIRHAND_APK"], source)
            with subprocess.Popen(
                [os.environ["DROIDNEST_ENGINE_RUNTIME"], "session", str(source)], env={"TMPDIR": temp},
                stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True,
            ) as child:
                try:
                    self.assertEqual(json.loads(child.stdout.readline())["event"], "ready")
                    source.unlink()
                    stdout, _ = child.communicate('{"command":"start_activity"}\n{"command":"shutdown"}\n',
                                                  timeout=110)
                    self.assertEqual(child.returncode, 0)
                    self.assertEqual(json.loads(stdout.splitlines()[1])["view"]["type"], "frame")
                finally:
                    if child.poll() is None:
                        child.kill()
            self.assertEqual(list(Path(temp).iterdir()), [])

    def test_login_validation_and_keyboard(self):
        inputs = [
            {"kind": "tap", "x": 200, "y": 535},
            {"kind": "tap", "x": 108, "y": 330},
            {"kind": "keyDown", "key": "1"},
            {"kind": "tap", "x": 344, "y": 40},
            {"kind": "keyDown", "key": "escape"},
            {"kind": "tap", "x": 344, "y": 40},
            {"kind": "tap", "x": 300, "y": 142},
            {"kind": "refresh"},
        ]
        commands = [{"command": "start_activity"}]
        for i, event in enumerate(inputs):
            event["modifiers"] = []
            commands.append({"command": "input", "requestId": str(i), "input": event})
        commands.append({"command": "shutdown"})
        with tempfile.TemporaryDirectory() as temp:
            result = subprocess.run(
                [os.environ["DROIDNEST_ENGINE_RUNTIME"], "session", os.environ["DROIDNEST_AIRHAND_APK"]],
                env={"TMPDIR": temp}, input="".join(json.dumps(item) + "\n" for item in commands),
                text=True, capture_output=True, timeout=120, check=True,
            )
            self.assertEqual(list(Path(temp).iterdir()), [])
        lines = result.stdout.splitlines()
        self.assertTrue(all(len(line) < 1048576 for line in lines))
        events = [json.loads(line) for line in lines]
        self.assertEqual([event["event"] for event in events],
                         ["ready", "activity", "view", "activity", "activity"] +
                         ["ack"] * len(inputs) + ["activity"] * 3 + ["stopped"])
        self.assertEqual(events[2]["interpretedJniCalls"], 1)
        pictures = []
        for sequence, event in enumerate([events[2]] + events[5:5 + len(inputs)], 1):
            view = event["view"]
            self.assertEqual(view["type"], "frame")
            self.assertEqual(view["sequence"], sequence)
            self.assertEqual((view["width"], view["height"]), (400, 760))
            png = base64.b64decode(view["png"], validate=True)
            self.assertTrue(png.startswith(b"\x89PNG\r\n\x1a\n"))
            self.assertGreater(len(png), 5000)
            if sequence > 1:
                self.assertEqual(event["requestId"], str(sequence - 2))
                self.assertEqual(event["ack"], {"kind": inputs[sequence - 2]["kind"], "handled": True})
                if event["ack"]["kind"] != "refresh":
                    self.assertTrue(png != pictures[-1], f"unchanged frame {sequence} for {inputs[sequence-2]}")
            pictures.append(png)


if __name__ == "__main__":
    unittest.main()
