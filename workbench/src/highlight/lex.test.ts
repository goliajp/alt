import { expect, test } from 'bun:test';
import { languageFor } from './languages';
import { lex, lexLines } from './lex';

const show = (text: string, name: string) => lex(text, languageFor(name)!).filter(token => token.kind).map(token => `${token.kind}:${token.text}`);
const whole = (text: string, name: string) => lex(text, languageFor(name)!).map(token => token.text).join('');

test('the tokens of a text joined are the text, whatever it holds', () => {
  const samples = ['fn main() { let s = r#"a "quoted" b"#; /* a /* nested */ c */ }', "let c = '\\''; let l: &'static str = \"x\\\"y\";", 'const a = `t ${1 + 2}\nmore`; // end', '{"a": [1, 2.5e-3, true, null], "b": "c:d"}', 'echo "$HOME" | grep -v x # c\nif [ -f a ]; then b; fi', '"unterminated\nnext line', '/* never closed', "'''open", '\u0000😀 émoji 中文 = 1'];
  for (const name of ['rs', 'ts', 'json', 'sh', 'py', 'toml', 'yaml', 'go', 'c', 'css', 'sql']) for (const sample of samples) expect(whole(sample, name)).toBe(sample);
});
test('Rust: comments nest, raw strings take no escapes, a lifetime is no character', () => {
  expect(show('/* a /* b */ c */ x', 'rs')).toEqual(['comment:/* a /* b */ c */']);
  expect(show('let s = r#"a "b" \\"#; x', 'rs')).toEqual(['keyword:let', 'string:r#"a "b" \\"#']);
  expect(show("fn f<'a>(x: &'a str) -> char { 'x' }", 'rs')).toEqual(['keyword:fn', "attr:'a", "attr:'a", 'type:str', 'type:char', "string:'x'"]);
  expect(show("'\\n' '\\u{1F600}' b'a'", 'rs')).toEqual(["string:'\\n'", "string:'\\u{1F600}'", "string:'a'"]);
  expect(show('#[derive(Clone, Debug)]\npub struct AccountRoute;', 'rs')).toEqual(['attr:#[derive(Clone, Debug)]', 'keyword:pub', 'keyword:struct', 'type:AccountRoute']);
  expect(show('println!("{}", Some(1_000u32)); x != y', 'rs')).toEqual(['fn:println', 'string:"{}"', 'literal:Some', 'number:1_000u32']);
  expect(show('// fn not_code()\nuse std::io;', 'rs')).toEqual(['comment:// fn not_code()', 'keyword:use']);
});
test('TypeScript: template strings run over lines, a name before a parenthesis is called', () => {
  expect(show('const a = `x\ny`; f(1)', 'ts')).toEqual(['keyword:const', 'string:`x\ny`', 'fn:f', 'number:1']);
  expect(show("import type { Foo } from './foo'; // c", 'tsx')).toEqual(['keyword:import', 'keyword:type', 'type:Foo', 'keyword:from', "string:'./foo'", 'comment:// c']);
  expect(show('0xff 1.5e-3 a1 x.2', 'js')).toEqual(['number:0xff', 'number:1.5e-3', 'number:2']);
  expect(show('"a\\"b" \'c\'', 'js')).toEqual(['string:"a\\"b"', "string:'c'"]);
});
test('a string that is not closed ends with its line, and a comment that is not closed with the text', () => {
  expect(show('"open\nlet x = 1;', 'rs')).toEqual(['string:"open', 'keyword:let', 'number:1']);
  expect(show('/* open\nlet', 'rs')).toEqual(['comment:/* open\nlet']);
});
test('keys of TOML, YAML and JSON, and the words of a shell', () => {
  expect(show('[package]\nname = "alt" # c\nedition = 2024\nok = true', 'toml')).toEqual(['attr:name', 'string:"alt"', 'comment:# c', 'attr:edition', 'number:2024', 'attr:ok', 'literal:true']);
  expect(show('{"a": "b", "c": [null]}', 'json')).toEqual(['attr:"a"', 'string:"b"', 'attr:"c"', 'literal:null']);
  expect(show('name: alt\non: true', 'yml')).toEqual(['attr:name', 'attr:on', 'literal:true']);
  expect(show('alt clone "$URL" | grep -v x # c\nif test -f a; then ./run.sh; fi', 'sh')).toEqual(['fn:alt', 'string:"$URL"', 'fn:grep', 'comment:# c', 'keyword:if', 'fn:test', 'keyword:then', 'fn:./run.sh', 'keyword:fi']);
  expect(show('echo $# a#b ${X:-y}', 'sh')).toEqual(['fn:echo', 'var:$#', 'var:${X:-y}']);
  expect(show('def f(x):\n    """doc\n    string"""\n    return None  # c', 'py')).toEqual(['keyword:def', 'fn:f', 'string:"""doc\n    string"""', 'keyword:return', 'literal:None', 'comment:# c']);
});
test('a file is in the language its name says, a fence in the one it names', () => {
  for (const [name, known] of [['crates/alt-server/src/lib.rs', true], ['Cargo.toml', true], ['Cargo.lock', true], ['a/b/Dockerfile', true], ['README.md', false], ['LICENSE', false], ['rust', true], ['constructor', false], ['__proto__', false], ['x.toString', false]] as const) expect(languageFor(name) !== undefined).toBe(known);
});
test('tokens are told line by line, one that runs over lines cut at each end', () => {
  const lines = lexLines('/* a\nb */ let x;\n\n"s"', languageFor('rs')!);
  expect(lines).toEqual([[{ kind: 'comment', text: '/* a' }], [{ kind: 'comment', text: 'b */' }, { kind: '', text: ' ' }, { kind: 'keyword', text: 'let' }, { kind: '', text: ' x;' }], [], [{ kind: 'string', text: '"s"' }]]);
  expect(lexLines('', languageFor('rs')!)).toEqual([[]]);
});
