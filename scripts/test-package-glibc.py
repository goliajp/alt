#!/usr/bin/env python3
"""Linux package floor checks: glibc and libgcc_s symbol versions, needed libraries."""

from pathlib import Path
import runpy
import unittest


PACKAGE = runpy.run_path(str(Path(__file__).resolve().parent / "package-internal.py"))


def symbols(*rows):
    """Rows of `objdump -T` output for undefined symbols: (flags, version, name)."""
    return "\n".join(f"0000000000000000 {flags:3} DF *UND*\t0000000000000000 ({version}) {name}"
                     for flags, version, name in rows)


HEADERS = """
alt:     file format elf64-x86-64

Program Header:
    PHDR off    0x0000000000000040 vaddr 0x0000000000000040 paddr 0x0000000000000040 align 2**3
  INTERP off    0x00000000000002a8 vaddr 0x00000000000002a8 paddr 0x00000000000002a8 align 2**0

Dynamic Section:
  NEEDED               libgcc_s.so.1
  NEEDED               libpthread.so.0
  NEEDED               libdl.so.2
  NEEDED               libc.so.6
  NEEDED               ld-linux-x86-64.so.2
  INIT                 0x0000000000034000
  FLAGS_1              0x0000000008000001

Version References:
  required from libgcc_s.so.1:
    0x0b792650 0x00 09 GCC_3.0
  required from libc.so.6:
    0x06969197 0x00 03 GLIBC_2.17
"""


class GlibcFloorTests(unittest.TestCase):
    def test_a_symbol_newer_than_the_floor_is_named_and_none_at_or_below_it(self):
        listing = symbols(("", "GLIBC_2.2.5", "syscall"), ("", "GLIBC_2.17", "clock_gettime"),
                          ("", "GLIBC_2.28", "renameat2"), ("w", "GLIBC_2.25", "getrandom"),
                          ("", "GLIBC_2.3.4", "__sprintf_chk"))
        self.assertEqual(PACKAGE["glibc_above"](listing),
                         ["getrandom (GLIBC_2.25)", "renameat2 (GLIBC_2.28)"])
        self.assertEqual(PACKAGE["glibc_above"]("(GLIBC_2.17) a\n(GLIBC_2.16) b"), [])


class GccFloorTests(unittest.TestCase):
    def test_libgcc_s_versions_up_to_gcc_4_8_pass_and_newer_ones_are_named(self):
        self.assertEqual(PACKAGE["GCC_FLOOR"], (4, 8, 0))
        listing = symbols(("", "GCC_3.0", "_Unwind_Resume"), ("", "GCC_3.3", "_Unwind_Backtrace"),
                          ("", "GCC_4.2.0", "_Unwind_GetIPInfo"), ("", "GCC_4.8.0", "__cpu_indicator_init"),
                          ("", "GCC_7.0.0", "__divmodti4"), ("w", "GCC_4.9.0", "__weak_one"),
                          ("", "GLIBC_2.28", "renameat2"))
        self.assertEqual(PACKAGE["versions_above"](listing, "GCC", PACKAGE["GCC_FLOOR"]),
                         ["__divmodti4 (GCC_7.0.0)", "__weak_one (GCC_4.9.0)"])

    def test_glibc_versions_are_not_read_as_libgcc_s_versions(self):
        listing = symbols(("", "GLIBC_2.34", "pthread_create"), ("", "GLIBC_PRIVATE", "_dl_x"))
        self.assertEqual(PACKAGE["versions_above"](listing, "GCC", PACKAGE["GCC_FLOOR"]), [])


class NeededTests(unittest.TestCase):
    def test_glibc_libraries_and_libgcc_s_are_allowed(self):
        self.assertEqual(PACKAGE["needed_outside"](HEADERS), [])

    def test_other_libraries_are_named_and_version_references_are_not_needed_entries(self):
        headers = HEADERS.replace("  INIT ", "  NEEDED               libstdc++.so.6\n"
                                             "  NEEDED               libssl.so.3\n  INIT ")
        self.assertEqual(PACKAGE["needed_outside"](headers), ["libssl.so.3", "libstdc++.so.6"])

    def test_libgcc_s_is_listed_apart_from_the_glibc_libraries(self):
        self.assertNotIn("libgcc_s.so.1", PACKAGE["NEEDED_ALLOWED"])
        self.assertEqual(PACKAGE["needed_outside"](HEADERS, PACKAGE["NEEDED_ALLOWED"]), ["libgcc_s.so.1"])


if __name__ == "__main__":
    unittest.main()
