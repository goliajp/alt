#!/usr/bin/env python3
"""Exercise the gate's command boundary without compiling the workspace."""

import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest


GATE = Path(__file__).resolve().with_name("gate.sh")
FAKE_CARGO = r'''#!/usr/bin/env python3
import json, os, sys
from pathlib import Path
args = sys.argv[1:]
with open(os.environ["GATE_CALLS"], "a") as log:
    log.write(json.dumps({"args": args, "cwd": os.getcwd(),
                          "corpus": os.environ.get("ALT_CORPUS"),
                          "old_bin": os.environ.get("ALT_OLD_BIN"),
                          "casefold": os.environ.get("ALT_CASEFOLD_DIR")}) + "\n")
if args[0] == os.environ.get("GATE_FAIL"):
    sys.exit(17)
if args[:3] == ["tree", "-i", "ureq"]:
    print(f"alt-wire-http v0.0.0 ({os.environ['PWD']}/crates/alt-wire-http)")
    owner = os.environ.get("GATE_HTTP_OWNER")
    if owner:
        print(f"{owner} v0.0.0 ({os.environ['PWD']}/crates/{owner})")
if args[:3] == ["tree", "-i", "async-openai"]:
    owner = os.environ.get("GATE_LLM_OWNER")
    if owner:
        print(f"{owner} v0.0.0 ({os.environ['PWD']}/crates/{owner})")
'''
FAKE_GIT = '#!/bin/sh\necho "git version ${GATE_GIT_VERSION:-2.56.1}"\n'


class Gate(unittest.TestCase):
    def setUp(self):
        # under /tmp: short enough for the sockets of the tests, wherever this runs
        self.tmp = tempfile.TemporaryDirectory(prefix="alt gate ", dir="/tmp")
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        (self.root / "scripts").mkdir()
        self.gate = self.root / "scripts/gate.sh"
        for script in (GATE, GATE.with_name("gate-env.sh"), GATE.with_name("llm-isolation.sh")):
            shutil.copyfile(script, self.root / "scripts" / script.name)
        (self.root / "scripts/test-package.py").write_text(
            "from pathlib import Path\nimport os,sys\n"
            "Path('package-called').write_text('yes')\n"
            "sys.exit(int(os.environ.get('GATE_PACKAGE_EXIT', '0')))\n"
        )
        (self.root / "scripts/test-package-shell.py").write_text("")
        (self.root / "scripts/zone-database.py").write_text(
            "from pathlib import Path\nimport os,sys\n"
            "Path('zones-called').write_text(' '.join(sys.argv[1:]))\n"
            "sys.exit(int(os.environ.get('GATE_ZONES_EXIT', '0')))\n"
        )
        for name in ("crates", "vendor", "fuzz", ".dev/corpus", "bin"):
            (self.root / name).mkdir(parents=True)
        for name, text in (("cargo", FAKE_CARGO), ("git", FAKE_GIT)):
            (self.root / "bin" / name).write_text(text)
            (self.root / "bin" / name).chmod(0o755)
        cargo = self.root / "bin/cargo"
        self.log = self.root / "calls.jsonl"
        self.env = dict(os.environ, PATH=f"{cargo.parent}:{os.environ['PATH']}",
                        GATE_CALLS=str(self.log), TMPDIR=str(self.root))
        for name in ("ALT_CORPUS", "GATE_FAIL", "GATE_PACKAGE_EXIT", "GATE_ZONES_EXIT",
                     "GATE_HTTP_OWNER", "GATE_LLM_OWNER", "GATE_GIT_VERSION",
                     "ALT_OLD_BIN", "ALT_CASEFOLD_DIR"):
            self.env.pop(name, None)
        # whether names that differ in case are one name where the tests run
        (self.root / "folds").mkdir()
        self.folds = (self.root / "FOLDS").exists()

    def older_build(self):
        """What the corpus class of alt-cli asks for beside a corpus."""
        self.env["ALT_OLD_BIN"] = str(self.root / "bin/cargo")
        if not self.folds:
            self.skipTest("the tests run where names that differ in case are two names")
        self.env["ALT_CASEFOLD_DIR"] = str(self.root / "folds")

    def run_gate(self, *args):
        self.log.unlink(missing_ok=True)
        result = subprocess.run(["sh", str(self.gate), *args], cwd="/",
                                env=self.env, text=True, capture_output=True)
        calls = [json.loads(line) for line in self.log.read_text().splitlines()] \
            if self.log.exists() else []
        return result, calls


class GateTests(Gate):
    def test_package_class_runs_without_cargo_and_rejects_scope(self):
        result, calls = self.run_gate("package")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(calls, [])
        self.assertTrue((self.root / "package-called").exists())
        self.assertEqual((self.root / "zones-called").read_text(), "--check --offline")
        for options in (["-p", "alt-cli"], ["--workspace"], ["--release"]):
            result, calls = self.run_gate("package", *options)
            self.assertEqual(result.returncode, 2)
            self.assertEqual(calls, [])

    def test_a_zone_database_that_is_not_what_its_sums_name_fails_the_package_class(self):
        self.env["GATE_ZONES_EXIT"] = "23"
        result, calls = self.run_gate("package")
        self.assertEqual(result.returncode, 23)
        self.assertNotIn(": OK", result.stdout)

    def test_package_failure_stops_full_gate_before_integration(self):
        self.env["GATE_PACKAGE_EXIT"] = "19"
        result, calls = self.run_gate("all", "-p", "alt-cli")
        self.assertEqual(result.returncode, 19)
        self.assertEqual([c["args"] for c in calls if c["args"][0] == "test"],
                         [["test", "--package", "alt-cli", "--lib", "--"]])
        self.assertNotIn(": OK", result.stdout)

    def test_scope_and_filter(self):
        result, calls = self.run_gate("it", "-p", "alt-cli", "--test", "it",
                                      "--filter", "workspace::undo", "--exact",
                                      "--release")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual([c["args"] for c in calls], [[
            "test", "--package", "alt-cli", "--test", "it", "--release",
            "--", "--exact", "workspace::undo"]])
        self.assertEqual(calls[0]["cwd"], str(self.root.resolve()))

    def test_unit_scope(self):
        result, calls = self.run_gate("unit", "--package", "alt-refs",
                                      "--filter", "transaction")
        self.assertEqual(result.returncode, 0, result.stderr)
        # a package whose tests need its hooks is built with them
        self.assertEqual(calls[0]["args"], ["test", "--package", "alt-refs", "--features",
                                         "hooks", "--lib", "--", "transaction"])

    def test_filters_are_literal_arguments(self):
        literal = 'a b; $(touch injected) `touch injected` *'
        result, calls = self.run_gate("it", "-p", "alt-cli", "--filter", literal)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(calls[0]["args"][-1], literal)
        self.assertFalse((self.root / "injected").exists())

    def test_lint_scope_keeps_global_policy(self):
        result, calls = self.run_gate("lint", "-p", "alt-cli", "--release")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual([c["args"] for c in calls[:2]], [
            ["fmt", "--package", "alt-cli", "--check"],
            ["clippy", "--package", "alt-cli", "--all-targets", "--release",
             "--", "-D", "warnings"]])
        self.assertTrue(all(c["args"][0] == "tree" for c in calls[2:]))
        self.assertGreater(len(calls), 2)

    def test_all_default_and_explicit_scopes(self):
        self.older_build()
        for options, scope, fmt_scope in [
            ([], ["--workspace"], ["--all"]),
            (["--workspace"], ["--workspace"], ["--all"]),
            (["-p", "alt-cli"], ["--package", "alt-cli"], ["--package", "alt-cli"]),
        ]:
            with self.subTest(options=options):
                result, calls = self.run_gate("all", *options)
                self.assertEqual(result.returncode, 0, result.stderr)
                commands = [c["args"] for c in calls if c["args"][0] != "tree"]
                # a run of the workspace runs each package with hooks once more with them
                hooked = [] if options[:1] == ["-p"] else [
                    ["--package", name, "--features", "hooks"] for name in ("alt-oplog", "alt-refs")]
                self.assertEqual(commands, [["fmt", *fmt_scope, "--check"]] + [
                    [command, *run, *rest] for command, rest in [
                        ("clippy", ["--all-targets", "--", "-D", "warnings"]),
                        ("test", ["--lib", "--"]),
                        ("test", ["--tests", "--"]),
                        ("test", ["--tests", "--", "--ignored"]),
                    ] for run in [scope, *hooked]])
                self.assertEqual(calls[-1]["corpus"], str(self.root.resolve() / ".dev/corpus"))

    def test_relative_corpus_override(self):
        (self.root / "custom corpus").mkdir()
        self.env["ALT_CORPUS"] = "custom corpus"
        self.older_build()
        result, calls = self.run_gate("corpus", "-p", "alt-cli", "--test", "it")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(calls[0]["corpus"], str(self.root.resolve() / "custom corpus"))

    def test_corpus_of_the_cli_asks_for_an_older_build_and_a_directory_that_folds_case(self):
        cli = ("corpus", "-p", "alt-cli", "--test", "it")
        # neither is asked for where the run reaches no test that needs it
        for reach in (("corpus", "-p", "alt-refs"), cli + ("--filter", "safe_directory")):
            result, calls = self.run_gate(*reach)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual((calls[0]["old_bin"], calls[0]["casefold"]), (None, None))
        result, calls = self.run_gate(*cli, "--filter", "mixed_versions")
        self.assertEqual((result.returncode, calls), (2, []))
        self.assertIn("set ALT_OLD_BIN", result.stderr)
        self.env["ALT_OLD_BIN"] = "bin/missing"
        result, calls = self.run_gate(*cli, "--filter", "mixed_versions")
        self.assertEqual((result.returncode, calls), (2, []))
        self.env["ALT_OLD_BIN"] = str(self.root / "bin/cargo")
        result, calls = self.run_gate(*cli, "--filter", "mixed_versions")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(calls[0]["old_bin"], str(self.root.resolve() / "bin/cargo"))
        # the directory: not named, named where it cannot be written in,
        # and named where the file system tells case apart or does not
        for reach in (cli, cli + ("--filter", "casefold")):
            result, calls = self.run_gate(*reach)
            self.assertEqual((result.returncode, calls), (2, []))
            self.assertIn("set ALT_CASEFOLD_DIR to a directory", result.stderr)
            self.assertIn("mkfs.ext4 -O casefold", result.stderr)
        self.env["ALT_CASEFOLD_DIR"] = str(self.root / "missing")
        result, calls = self.run_gate(*cli, "--filter", "casefold")
        self.assertEqual((result.returncode, calls), (2, []))
        self.assertIn("cannot write in ALT_CASEFOLD_DIR", result.stderr)
        self.env["ALT_CASEFOLD_DIR"] = str(self.root / "folds")
        result, calls = self.run_gate(*cli, "--filter", "casefold")
        self.assertEqual(list((self.root / "folds").iterdir()), [])
        if self.folds:
            self.assertEqual(result.returncode, 0, result.stderr)
            # the directory, under whichever spelling the system gives back
            self.assertEqual(calls[0]["casefold"].lower(), str(self.root.resolve() / "folds").lower())
        else:
            self.assertEqual((result.returncode, calls), (2, []))
            self.assertIn("is on a file system that tells case apart", result.stderr)

    def test_it_of_the_cli_runs_its_casefold_tests_where_their_directory_is_named(self):
        fast = ["test", "--package", "alt-cli", "--tests", "--"]
        folded = ["test", "--package", "alt-cli", "--test", "it", "--", "--ignored", "casefold"]
        result, calls = self.run_gate("it", "-p", "alt-cli")
        self.assertEqual([c["args"] for c in calls], [fast])
        not_run = "gate.sh it: casefold tests of alt-cli not run: ALT_CASEFOLD_DIR is not set"
        self.assertIn(not_run, result.stderr)
        self.env["ALT_CASEFOLD_DIR"] = str(self.root / "folds")
        result, calls = self.run_gate("it", "-p", "alt-cli")
        self.assertEqual(list((self.root / "folds").iterdir()), [])
        if self.folds:
            self.assertEqual((result.returncode, [c["args"] for c in calls]), (0, [fast, folded]))
        else:
            self.assertEqual((result.returncode, [c["args"] for c in calls]), (2, [fast]))
            self.assertIn("is on a file system that tells case apart", result.stderr)
        # no other package has such tests, and a filter that reaches none runs none
        scopes = (["-p", "alt-web"], ["-p", "alt-cli", "--filter", "tag_git"])
        for scope in scopes:
            self.assertEqual(len(self.run_gate("it", *scope)[1]), 1)
        # and is told of none that did not run
        del self.env["ALT_CASEFOLD_DIR"]
        for scope in scopes:
            self.assertNotIn("not run", self.run_gate("it", *scope)[0].stderr)

    def test_corpus_filter_covers_ignored_library_tests_without_target(self):
        result, calls = self.run_gate("corpus", "-p", "alt-server-store",
                                      "--filter", "catalog::blocks::", "--release")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual([c["args"] for c in calls], [
            ["test", "--package", "alt-server-store", "--tests", "--release",
             "--", "--ignored", "catalog::blocks::"]])

    def test_missing_corpus_fails_before_cargo(self):
        self.env["ALT_CORPUS"] = "missing corpus"
        result, calls = self.run_gate("corpus", "-p", "alt-cli")
        self.assertEqual(result.returncode, 2)
        self.assertEqual(calls, [])

    def test_invalid_arguments_never_run_cargo(self):
        cases = [[], ["unknown"], ["unit", "--pakage", "alt-cli"], ["unit", "alt-cli"],
                 ["unit", "--"], ["unit", "--release=yes"], ["unit", "--package", "alt-*"], ["unit", "--exact"],
                 ["unit", "--filter", "x"], ["it", "--test", "it"],
                 ["unit", "-p", "a", "--test", "it"], ["all", "-p", "a", "--filter", "x"],
                 ["lint", "-p", "a", "--filter", "x"], ["unit", "-p", "a", "--workspace"],
                 ["unit", "--workspace", "-p", "a"], ["unit", "--workspace", "--workspace"],
                 ["unit", "-p", "a", "-p", "b"], ["unit", "--release", "--release"],
                 ["unit", "-p", "a", "--filter", "x", "--filter", "y"],
                 ["it", "-p", "a", "--test", "it", "--test", "it"],
                 ["unit", "-p", "a", "--filter", "x", "--exact", "--exact"]]
        for option in ("-p", "--package", "--test", "--filter"):
            for tail in ([], [""], ["--release"]):
                cases.append(["it", option, *tail])
        for args in cases:
            with self.subTest(args=args):
                result, calls = self.run_gate(*args)
                self.assertEqual(result.returncode, 2, result.stdout)
                self.assertEqual(calls, [])
                self.assertNotIn(": OK", result.stdout)

    def test_failure_stops_all(self):
        for command in ("fmt", "clippy", "test", "tree"):
            with self.subTest(command=command):
                self.env["GATE_FAIL"] = command
                result, calls = self.run_gate("all", "-p", "alt-cli")
                self.assertNotEqual(result.returncode, 0)
                self.assertNotIn(": OK", result.stdout)
                self.assertEqual(calls[-1]["args"][0], command)
                if command != "tree":
                    self.assertEqual(result.returncode, 17)

    def test_help_does_not_run_cargo(self):
        for args in (["--help"], ["unit", "--help"]):
            result, calls = self.run_gate(*args)
            self.assertEqual(result.returncode, 0)
            self.assertIn("Usage:", result.stdout)
            self.assertEqual(calls, [])


if __name__ == "__main__":
    unittest.main()
