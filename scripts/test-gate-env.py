#!/usr/bin/env python3
"""Exercise what the gate asks of the TMPDIR the tests run in."""

import importlib.util
import os
from pathlib import Path
import subprocess
import unittest

spec = importlib.util.spec_from_file_location("test_gate", Path(__file__).with_name("test-gate.py"))
gate = importlib.util.module_from_spec(spec)
spec.loader.exec_module(gate)


class EnvironmentTests(gate.Gate):
    def setUp(self):
        super().setUp()
        self.tmp_dir = self.root / "t"
        self.tmp_dir.mkdir()
        self.env["TMPDIR"] = str(self.tmp_dir)

    def test_a_tmpdir_too_long_for_the_sockets_of_the_tests_stops_them_before_cargo(self):
        written = self.tmp_dir.resolve()
        room = 104 if os.uname().sysname == "Darwin" else 108
        # the directory of a run is named alt-gate.<pid> under TMPDIR
        fits = room - 48 - 1 - len(str(written)) - len("/alt-gate.") - len("/") - 7
        for name, ok in (("x" * fits, True), ("x" * (fits + 12), False)):
            deep = self.tmp_dir / name
            deep.mkdir()
            self.env["TMPDIR"] = str(deep)
            result, calls = self.run_gate("unit")
            if ok:
                self.assertEqual(result.returncode, 0, result.stderr)
            else:
                self.assertEqual(result.returncode, 2, result.stderr)
                self.assertIn("TMPDIR is too long for the tests", result.stderr)
                self.assertEqual(calls, [])
            self.assertEqual(list(deep.iterdir()), [])
            result, _ = self.run_gate("lint")
            self.assertEqual(result.returncode, 0, result.stderr)

    def test_what_a_run_left_with_the_number_of_this_one_is_removed(self):
        left = 'mkdir "$TMPDIR/alt-gate.$$" && : > "$TMPDIR/alt-gate.$$/old" && ' \
            '. scripts/gate-tmp.sh && own_tmp && ls -A "$TMPDIR"'
        result = subprocess.run(["sh", "-eu", "-c", left], cwd=self.root, env=self.env,
                                text=True, capture_output=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout, "")
        self.assertEqual(list(self.tmp_dir.iterdir()), [])

    def test_what_a_run_left_that_cannot_be_removed_does_not_stop_the_gate(self):
        if os.geteuid() == 0:
            self.skipTest("root removes it all the same")
        # no process has a number that large
        held = self.tmp_dir / "alt-gate.999999999" / "held"
        held.mkdir(parents=True)
        (held / "file").write_text("")
        held.chmod(0o500)
        self.addCleanup(held.chmod, 0o700)
        result, _ = self.run_gate("unit")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertTrue((held / "file").exists())


if __name__ == "__main__":
    unittest.main()
