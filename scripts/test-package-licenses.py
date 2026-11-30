#!/usr/bin/env python3
"""The licences of the data the binaries carry go with every package of them."""

import hashlib
import json
from pathlib import Path
import platform
import runpy
import unittest


# the packages and bundles of the installer boundary tests, made as there
BOUNDARY = runpy.run_path(str(Path(__file__).with_name("test-package.py")))
M = BOUNDARY["M"]
NOTICE = "LICENSE-THIRD-PARTY.md"


@unittest.skipUnless((platform.system(), platform.machine()) in M["TARGETS"],
                     "internal installer supports macOS arm64 and Linux x86_64")
class PackageLicenceTests(unittest.TestCase):
    setUp = BOUNDARY["PackageTests"].setUp
    tearDown = BOUNDARY["PackageTests"].tearDown
    make_package = BOUNDARY["PackageTests"].make_package

    def test_a_package_of_the_format_before_the_data_licences_still_verifies(self):
        earlier = self.make_package("three", "0.1.0-internal.3", "alt-internal-package-v3")
        self.assertFalse((earlier / NOTICE).exists())
        self.assertTrue((self.package / NOTICE).is_file())
        M["install"](earlier, self.prefix)
        after = M["install"](self.package, self.prefix)
        self.assertEqual(len(after["releases"]), 2)
        self.assertTrue((self.prefix / "current" / NOTICE).is_file())
        # and one of the present format without them is refused
        (self.package / NOTICE).unlink()
        path = self.package / "manifest.json"
        manifest = json.loads(path.read_text())
        del manifest["files"][NOTICE]
        path.write_text(json.dumps(manifest))
        with self.assertRaisesRegex(ValueError, "payload inventory"):
            M["verify_package"](self.package)


class BundleLicenceTests(unittest.TestCase):
    setUp = BOUNDARY["ServerBundleTests"].setUp
    tearDown = BOUNDARY["ServerBundleTests"].tearDown
    make_bundle = BOUNDARY["ServerBundleTests"].make_bundle

    def rewritten(self, root, change):
        manifest = json.loads((root / "bundle.json").read_text())
        change(manifest["files"])
        (root / "bundle.json").write_text(json.dumps(manifest))

    def test_format_four_is_the_bundle_without_them_and_format_five_the_one_with_them(self):
        four, five = self.make_bundle(4), self.make_bundle(5)
        # format 4 as it was built before there was a format 5
        self.assertFalse((four / NOTICE).exists())
        self.assertTrue((four / "edge_network.py").is_file())
        self.assertEqual(self.manager["bundle"](four)["format"], 4)
        self.assertTrue((five / NOTICE).is_file())
        self.assertEqual(self.manager["bundle"](five)["format"], 5)

    def test_format_five_without_them_is_refused(self):
        five = self.make_bundle(5)
        self.rewritten(five, lambda files: files.pop(NOTICE))
        with self.assertRaisesRegex(ValueError, "bundle file set is incomplete"):
            self.manager["bundle"](five)

    def test_format_four_with_them_is_a_file_set_no_format_has(self):
        four = self.make_bundle(4)
        (four / NOTICE).write_bytes(b"x")
        self.rewritten(four, lambda files: files.update({NOTICE: hashlib.sha256(b"x").hexdigest()}))
        with self.assertRaisesRegex(ValueError, "bundle file set is incomplete"):
            self.manager["bundle"](four)


if __name__ == "__main__":
    unittest.main()
