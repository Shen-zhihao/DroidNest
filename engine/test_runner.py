import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

ENGINE = Path(__file__).resolve().parent


class RunnerTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.private = self.root / 'secret'
        self.private.write_text('private')
        self.classes = self.root / 'classes'
        source = ENGINE / 'src/test/java/dev/droidnest/engine/IsolationTest.java'
        subprocess.run(['javac', '-d', str(self.classes), str(source)], check=True)

    def launch(self, *args):
        return subprocess.run(
            [sys.executable, '-B', str(ENGINE / 'run.py'), str(self.classes), *args],
            capture_output=True, text=True, timeout=10,
            env=dict(os.environ, TMPDIR=str(self.root)),
        )

    def test_private_scratch_only(self):
        result = self.launch('isolation', str(self.private))
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout.strip(), 'isolated')
        self.assertEqual(self.private.read_text(), 'private')
        self.assertEqual(sorted(p.name for p in self.root.iterdir()), ['classes', 'secret'])

    def test_deadline(self):
        self.assertEqual(self.launch('isolation', 'wait').returncode, 124)
        self.assertEqual(sorted(p.name for p in self.root.iterdir()), ['classes', 'secret'])

    def test_wrong_archive_rejected_before_launch(self):
        result = self.launch('native', str(self.private))
        self.assertIn('archive_identity_mismatch', result.stderr)
        self.assertNotEqual(result.returncode, 0)


if __name__ == '__main__':
    unittest.main()
