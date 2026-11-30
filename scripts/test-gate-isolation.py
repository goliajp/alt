#!/usr/bin/env python3
"""Exercise the LLM isolation check of the lint class through the gate."""

import importlib.util
from pathlib import Path
import shutil
import unittest

spec = importlib.util.spec_from_file_location("test_gate", Path(__file__).with_name("test-gate.py"))
gate = importlib.util.module_from_spec(spec)
spec.loader.exec_module(gate)


class IsolationTests(gate.Gate):
    def test_isolation_scan_errors_fail_the_gate(self):
        for directory in ("crates", "vendor", "fuzz"):
            with self.subTest(directory=directory):
                (self.root / directory).rmdir()
                try:
                    result, _ = self.run_gate("lint", "-p", "alt-cli")
                    self.assertNotEqual(result.returncode, 0, result.stderr)
                    self.assertNotIn(": OK", result.stdout)
                finally:
                    (self.root / directory).mkdir()

    def test_isolation_scan_rejects_forbidden_source_in_each_tree(self):
        for directory in ("crates", "vendor", "fuzz"):
            with self.subTest(directory=directory):
                source = self.root / directory / "forbidden.rs"
                source.write_text("use openai::Client;\n")
                try:
                    result, _ = self.run_gate("lint", "-p", "alt-cli")
                    self.assertNotEqual(result.returncode, 0, result.stderr)
                    self.assertIn("LLM reference in core source", result.stderr)
                    self.assertNotIn(": OK", result.stdout)
                finally:
                    source.unlink()

    def test_isolation_scan_execution_error_is_not_a_clean_result(self):
        real_grep = shutil.which("grep")
        self.assertIsNotNone(real_grep)
        grep = self.root / "bin/grep"
        grep.write_text(
            "#!/usr/bin/env python3\nimport os,sys\n"
            "if sys.argv[1:2] == ['-rniE']: sys.exit(2)\n"
            f"os.execv({real_grep!r}, [{real_grep!r}, *sys.argv[1:]])\n"
        )
        grep.chmod(0o755)
        result, _ = self.run_gate("lint", "-p", "alt-cli")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("source scan failed (exit 2)", result.stderr)
        self.assertNotIn(": OK", result.stdout)

    def test_server_transport_is_allowed_but_core_http_and_server_llm_are_denied(self):
        self.env["GATE_HTTP_OWNER"] = "alt-server"
        result, _ = self.run_gate("lint", "-p", "alt-server")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.env["GATE_HTTP_OWNER"] = "alt-cloud-client"
        result, _ = self.run_gate("lint", "-p", "alt-cloud-client")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.env["GATE_HTTP_OWNER"] = "golia-platform-contract"
        result, _ = self.run_gate("lint", "-p", "alt-cloud-client")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("golia-platform-contract depends on HTTP", result.stderr)
        self.env["GATE_HTTP_OWNER"] = "alt-server-store"
        result, _ = self.run_gate("lint", "-p", "alt-server")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("alt-server-store depends on HTTP", result.stderr)
        self.env["GATE_HTTP_OWNER"] = "alt-server"
        self.env["GATE_LLM_OWNER"] = "alt-server"
        result, _ = self.run_gate("lint", "-p", "alt-server")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("alt-server pulls in", result.stderr)


if __name__ == "__main__":
    unittest.main()
