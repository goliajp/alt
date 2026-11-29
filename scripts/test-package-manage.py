#!/usr/bin/env python3
"""The scripts a server bundle is managed with read no name that nothing defines.

A name a function reads is looked up when the function runs: one that was
moved to another file and is still read where it was is found by no compiler,
and by a test only where the test runs that line. These tests read the scripts
as the interpreter scopes them, and run none of them."""

import ast
import builtins
from pathlib import Path
import symtable
import unittest

HERE = Path(__file__).resolve().parent.parent / 'self-hosted'
SCRIPTS = ['manage.py', 'edge_network.py', 'image_identity.py']
# what manage.py names the other scripts by, once it has run them
LOADED = {'NETWORK': 'edge_network.py', 'IMAGES': 'image_identity.py'}


def defined(table):
    """the names the top level of a script binds"""
    return {s.get_name() for s in table.get_symbols() if s.is_assigned() or s.is_imported() or s.is_namespace()}


def undefined(table, top, path=()):
    """every name a scope of `table` reads from the top level that the top level does not bind"""
    found = []
    for symbol in table.get_symbols():
        name = symbol.get_name()
        outer = symbol.is_global() if table.get_type() != 'module' else not (symbol.is_assigned() or symbol.is_imported() or symbol.is_namespace())
        if symbol.is_referenced() and outer and name not in top and not hasattr(builtins, name) and name != '__file__':
            found.append('.'.join((*path, name)))
    for child in table.get_children():
        found += undefined(child, top, (*path, child.get_name()))
    return found


class ManageScriptTests(unittest.TestCase):
    def tables(self):
        return {name: symtable.symtable((HERE / name).read_text(), name, 'exec') for name in SCRIPTS}

    def test_every_name_a_script_reads_is_one_it_defines(self):
        for name, table in self.tables().items():
            self.assertEqual(undefined(table, defined(table)), [], name)

    def test_every_name_asked_of_another_script_is_one_that_script_defines(self):
        tables = self.tables()
        asked = []
        for node in ast.walk(ast.parse((HERE / 'manage.py').read_text())):
            if isinstance(node, ast.Subscript) and isinstance(node.value, ast.Name) and node.value.id in LOADED:
                self.assertIsInstance(node.slice, ast.Constant, 'a name asked of another script is written out')
                asked.append((LOADED[node.value.id], node.slice.value))
        self.assertTrue(asked)
        missing = [(script, name) for script, name in asked if name not in defined(tables[script])]
        self.assertEqual(missing, [])

    def test_a_name_nothing_defines_is_found(self):
        source = "import os\nKEPT = 1\ndef start(directory):\n    local = os.getcwd()\n    return network_of(directory, local, KEPT, len(local))\n"
        table = symtable.symtable(source, 'moved.py', 'exec')
        self.assertEqual(undefined(table, defined(table)), ['start.network_of'])


if __name__ == "__main__":
    unittest.main()
