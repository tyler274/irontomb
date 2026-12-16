"""Exercise the runner with synthetic child results, never running Cargo."""

import runpy
import subprocess
import sys
import unittest
from pathlib import Path
from unittest.mock import patch


DEADLOCK = (
    "\nthread 'main' (1) panicked at /registry/loom-0.7.3/src/rt/execution.rs:215:13:\n"
    "deadlock; threads = [(Id(0), Blocked(Location(None))), (Id(1), Terminated), (Id(2), Terminated)]\n"
)


class RunnerTests(unittest.TestCase):
    def run_fixture(self, counts="53 36", code=-6, diagnostic=DEADLOCK):
        artifacts = b"\n".join(
            b'{"reason":"compiler-artifact","target":{"name":"' + name + b'"},"filenames":["test.rlib"]}'
            for name in (b"irontomb_core", b"irontomb_store", b"loom", b"tempfile")
        )
        child = subprocess.CompletedProcess([], code, "", diagnostic)
        with patch("builtins.print"), patch.object(sys, "argv", ["run.py", "--self-test"]), patch.object(
            subprocess, "check_output", side_effect=[artifacts, f"winner schedules: {counts}\n"]
        ), patch.object(subprocess, "run", return_value=child):
            runpy.run_path(str(Path(__file__).with_name("run.py")))

    def test_reject_truncated_counts(self):
        with self.assertRaisesRegex(SystemExit, "coverage"):
            self.run_fixture(counts="1 1")

    def test_reject_timeout_with_deadlock_text(self):
        with self.assertRaisesRegex(SystemExit, "deadlock"):
            self.run_fixture(code=124)

    def test_reject_unrelated_panic(self):
        with self.assertRaisesRegex(SystemExit, "deadlock"):
            self.run_fixture(diagnostic="unrelated panic\n" + DEADLOCK)

    def test_reject_empty_output(self):
        with self.assertRaisesRegex(SystemExit, "coverage"):
            self.run_fixture(counts="")

    def test_reject_unrelated_status(self):
        with self.assertRaisesRegex(SystemExit, "deadlock"):
            self.run_fixture(code=1)


if __name__ == "__main__":
    unittest.main()
