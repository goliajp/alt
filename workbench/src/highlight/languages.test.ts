import { expect, test } from 'bun:test';
import { languageFor } from './languages';
import { lex } from './lex';

const told = (text: string, name: string) => {
  const tokens = lex(text, languageFor(name)!);
  // whatever is told, nothing of the text is lost or moved
  expect(tokens.map(token => token.text).join('')).toBe(text);
  return tokens.filter(token => token.kind).map(token => `${token.kind}:${token.text}`);
};

test('Rust', () => {
  expect(told('// c\nfn f(n: u32) -> Option<Vec<u8>> { let s = "a\\"b"; None } /* d */ 0x1f', 'src/lib.rs')).toEqual(['comment:// c', 'keyword:fn', 'fn:f', 'type:u32', 'type:Option', 'type:Vec', 'type:u8', 'keyword:let', 'string:"a\\"b"', 'literal:None', 'comment:/* d */', 'number:0x1f']);
});
test('TypeScript and JavaScript', () => {
  expect(told('// c\nexport const n: number = 42; /* d */ let s = \'a\'; new Map()', 'a.ts')).toEqual(['comment:// c', 'keyword:export', 'keyword:const', 'type:number', 'number:42', 'comment:/* d */', 'keyword:let', "string:'a'", 'keyword:new', 'fn:Map']);
  expect(told('const a = `x ${f(`in ${1}` + "}")} y`; return null', 'a.jsx')).toEqual(['keyword:const', 'string:`x ${f(`in ${1}` + "}")} y`', 'keyword:return', 'literal:null']);
  for (const name of ['a.tsx', 'a.mjs', 'a.cjs', 'a.mts', 'js', 'typescript', 'javascript']) expect(languageFor(name)).toBe(languageFor('ts'));
});
test('Python', () => {
  expect(told('# c\n@cache\ndef f(x: int) -> str:\n    return "a" if x == 0x10 else None', 'a.py')).toEqual(['comment:# c', 'attr:@cache', 'keyword:def', 'fn:f', 'type:int', 'type:str', 'keyword:return', 'string:"a"', 'keyword:if', 'number:0x10', 'keyword:else', 'literal:None']);
  expect(told('s = """a \\""" b"""\nx = 1', 'python')).toEqual(['string:"""a \\""" b"""', 'number:1']);
});
test('Go', () => {
  expect(told('// c\nfunc main() { var s string = `raw\\`; n := 10; return nil } /* d */', 'main.go')).toEqual(['comment:// c', 'keyword:func', 'fn:main', 'keyword:var', 'type:string', 'string:`raw\\`', 'number:10', 'keyword:return', 'literal:nil', 'comment:/* d */']);
});
test('C and C++', () => {
  expect(told('// c\nstatic int f(void) { const char *s = "a"; return NULL; } /* d */ 3.5f', 'a.c')).toEqual(['comment:// c', 'keyword:static', 'type:int', 'fn:f', 'type:void', 'keyword:const', 'type:char', 'string:"a"', 'keyword:return', 'literal:NULL', 'comment:/* d */', 'number:3.5f']);
  for (const name of ['a.h', 'a.cc', 'a.cpp', 'a.hpp', 'a.cxx', 'a.hh', 'c++', 'cpp']) expect(languageFor(name)).toBe(languageFor('c'));
});
test('Java', () => {
  expect(told('// c\n@Override\npublic final class A { int n = 42; String s = "a"; char c = \'x\'; Object o = null; } /* d */', 'A.java')).toEqual(['comment:// c', 'attr:@Override', 'keyword:public', 'keyword:final', 'keyword:class', 'type:int', 'number:42', 'type:String', 'string:"a"', 'type:char', "string:'x'", 'type:Object', 'literal:null', 'comment:/* d */']);
  expect(told('String s = """\n  a "b"\n  """;', 'java')).toEqual(['type:String', 'string:"""\n  a "b"\n  """']);
});
test('Kotlin', () => {
  expect(told('// c\ndata class A(val n: Int = 42) { fun f(): String? = null } /* a /* b */ c */ "s"', 'A.kt')).toEqual(['comment:// c', 'keyword:data', 'keyword:class', 'fn:A', 'keyword:val', 'type:Int', 'number:42', 'keyword:fun', 'fn:f', 'type:String', 'literal:null', 'comment:/* a /* b */ c */', 'string:"s"']);
  expect(told('val s = """a\\"""\nval x = true', 'build.gradle.kts')).toEqual(['keyword:val', 'string:"""a\\"""', 'keyword:val', 'literal:true']);
});
test('Swift', () => {
  expect(told('// c\n@main\nstruct A { let n: Int = 42; func f() -> String? { return nil } } /* a /* b */ c */ "s"', 'A.swift')).toEqual(['comment:// c', 'attr:@main', 'keyword:struct', 'keyword:let', 'type:Int', 'number:42', 'keyword:func', 'fn:f', 'type:String', 'keyword:return', 'literal:nil', 'comment:/* a /* b */ c */', 'string:"s"']);
});
test('Shell', () => {
  expect(told('#!/bin/sh\nif [ -f a ]; then wc -l "$f" 2>/dev/null; fi # c', 'run.sh')).toEqual(['comment:#!/bin/sh', 'keyword:if', 'keyword:then', 'fn:wc', 'string:"$f"', 'number:2', 'keyword:fi', 'comment:# c']);
  for (const name of ['.bashrc', 'home/.zshrc', '.profile', 'bash', 'zsh', 'sh', 'a.bash', 'a.zsh']) expect(languageFor(name)).toBe(languageFor('shell'));
});
test('SQL', () => {
  expect(told("-- c\nSELECT id, count(*) FROM t WHERE name = 'a' AND n > 10 /* d */ limit 5", 'a.sql')).toEqual(['comment:-- c', 'keyword:SELECT', 'fn:count', 'keyword:FROM', 'keyword:WHERE', "string:'a'", 'keyword:AND', 'number:10', 'comment:/* d */', 'keyword:limit', 'number:5']);
});
test('TOML', () => {
  expect(told("# c\n[package]\nname = \"alt\"\nopt-level = 3\npath = '''a\\'''\nok = true", 'Cargo.toml')).toEqual(['comment:# c', 'attr:name', 'string:"alt"', 'attr:opt-level', 'number:3', 'attr:path', "string:'''a\\'''", 'attr:ok', 'literal:true']);
});
test('YAML', () => {
  expect(told('# c\nname: "alt"\ncount: 3\n"quoted": \'s\'\nok: true', 'a.yaml')).toEqual(['comment:# c', 'attr:name', 'string:"alt"', 'attr:count', 'number:3', 'attr:"quoted"', "string:'s'", 'attr:ok', 'literal:true']);
  expect(languageFor('a.yml')).toBe(languageFor('yaml'));
});
test('JSON', () => {
  expect(told('{"a": "b", "n": [1, -2.5e3, true, null]}', 'a.json')).toEqual(['attr:"a"', 'string:"b"', 'attr:"n"', 'number:1', 'number:2.5e3', 'literal:true', 'literal:null']);
});
test('Markdown', () => {
  expect(told('# Title\n\n- item with `code` and [a link](https://example.com/x)\n> quoted <!-- c -->\n1. one\n\n```rs\nfn f() {}\n```\nplain # no heading', 'README.md')).toEqual(['keyword:# Title', 'keyword:-', 'string:`code`', 'attr:https://example.com/x', 'keyword:>', 'comment:<!-- c -->', 'keyword:1.', 'string:```rs\nfn f() {}\n```']);
  expect(told('a ``b ` c`` d ` e\n<!-- open\nstill -->after `x`\n~~~\nnever closed', 'markdown')).toEqual(['string:``b ` c``', 'comment:<!-- open', 'comment:still -->', 'string:`x`', 'string:~~~\nnever closed']);
});
test('HTML', () => {
  expect(told('<!DOCTYPE html>\n<!-- c -->\n<a href="x" class=b hidden>1 &amp; 2</a><br/>', 'index.html')).toEqual(['keyword:<!DOCTYPE html>', 'comment:<!-- c -->', 'keyword:a', 'attr:href', 'string:"x"', 'attr:class', 'string:b', 'attr:hidden', 'literal:&amp;', 'keyword:a', 'keyword:br']);
  expect(told('<script type="module">const n = 1; // c\n</SCRIPT><style>a { color: red; } /* d */</style><p>', 'a.htm')).toEqual(['keyword:script', 'attr:type', 'string:"module"', 'keyword:const', 'number:1', 'comment:// c', 'keyword:SCRIPT', 'keyword:style', 'comment:/* d */', 'keyword:style', 'keyword:p']);
  for (const name of ['a.xml', 'a.svg', 'html', 'xml']) expect(languageFor(name)).toBe(languageFor('a.html'));
});
test('CSS', () => {
  expect(told('/* c */\n@media (min-width: 10px) { a { content: "x"; margin: 0 !important; width: calc(1px + 2em); } }', 'a.css')).toEqual(['comment:/* c */', 'attr:@media', 'number:10px', 'string:"x"', 'number:0', 'keyword:important', 'fn:calc', 'number:1px', 'number:2em']);
});
test('Dockerfile', () => {
  expect(told('# c\nFROM rust:1 AS build\nrun cargo build --release && echo "$HOME" ${TARGET}\nCOPY --from=build /a /b', 'Dockerfile')).toEqual(['comment:# c', 'keyword:FROM', 'number:1', 'keyword:run', 'string:"$HOME"', 'var:${TARGET}', 'keyword:COPY']);
  for (const name of ['a/Dockerfile.dev', 'Containerfile', 'dockerfile', 'docker', 'x.dockerfile']) expect(languageFor(name)).toBe(languageFor('Dockerfile'));
});
test('Makefile', () => {
  expect(told('# c\nCC := gcc\n.PHONY: all\nall: main.o\n\t$(CC) -o $@ $< "s" 2\nifeq ($(OS),Linux)\ninclude x.mk\nendif', 'Makefile')).toEqual(['comment:# c', 'attr:CC', 'attr:.PHONY', 'attr:all', 'var:$(CC)', 'var:$@', 'var:$<', 'string:"s"', 'number:2', 'keyword:ifeq', 'var:$(OS)', 'keyword:include', 'keyword:endif']);
  for (const name of ['GNUmakefile', 'rules.mk', 'make', 'makefile']) expect(languageFor(name)).toBe(languageFor('Makefile'));
});
