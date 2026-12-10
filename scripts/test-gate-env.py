#!/usr/bin/env python3
"""Exercise what the gate asks of where the tests run: git and TMPDIR."""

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

    def test_a_git_older_than_2_56_stops_the_test_classes_before_cargo(self):
        for version in ("2.47.3", "2.54.0 (Apple Git-154)", "1.99.0"):
            self.env["GATE_GIT_VERSION"] = version
            for args in (["unit"], ["it", "-p", "alt-cli"], ["all"]):
                result, calls = self.run_gate(*args)
                self.assertEqual(result.returncode, 2, (version, args, result.stderr))
                self.assertIn("git 2.56 or later", result.stderr)
                self.assertEqual(calls, [])
            result, _ = self.run_gate("lint")
            self.assertEqual(result.returncode, 0, result.stderr)
        for version in ("2.56.0", "2.57.1", "3.0.0"):
            self.env["GATE_GIT_VERSION"] = version
            result, _ = self.run_gate("unit")
            self.assertEqual(result.returncode, 0, (version, result.stderr))

    def test_a_tmpdir_too_long_for_the_sockets_of_the_tests_stops_them_before_cargo(self):
        written = self.tmp_dir.resolve()
        room = 104 if os.uname().sysname == "Darwin" else 108
        # the directory of a run is named alt-gate.<pid> under TMPDIR
        fits = room - 48 - 1 - len(str(written)) - len("/alt-gate.") - len("/") - 7
        for name, ok in (("x" * fits, True), ("x" * (fits + 12), False)):
            deep = self.tmp_dir / name
            deep.mkdir()
            self.env["TMPDIR"] = str(deep)
            for args in (["unit"], ["it", "-p", "alt-cli"]):
                result, calls = self.run_gate(*args)
                if ok:
                    self.assertEqual(result.returncode, 0, (args, result.stderr))
                else:
                    self.assertEqual(result.returncode, 2, (args, result.stderr))
                    self.assertIn("TMPDIR is too long for the tests", result.stderr)
                    self.assertEqual(calls, [])
            self.assertEqual(list(deep.iterdir()), [])
            # the tests of the other packages bind no local socket
            for args in (["lint"], ["unit", "-p", "alt-refs"], ["it", "-p", "alt-odb"]):
                result, calls = self.run_gate(*args)
                self.assertEqual(result.returncode, 0, (args, result.stderr))
                self.assertNotEqual(calls, [], args)

    def test_what_a_run_left_with_the_number_of_this_one_is_removed(self):
        left = 'mkdir "$TMPDIR/alt-gate.$$" && : > "$TMPDIR/alt-gate.$$/old" && ' \
            '. scripts/gate-env.sh && own_tmp && ls -A "$TMPDIR"'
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
