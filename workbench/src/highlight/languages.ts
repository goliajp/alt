/** How the text of one language is cut into tokens. What a language lacks is left out. */
export type Language = {
  keywords: Set<string>;
  literals: Set<string>;
  types: Set<string>;
  lineComments: string[];
  blockComments: [string, string][];
  /** a block comment may hold another, as in Rust */
  nestedComments?: boolean;
  /** the characters that open and close a string on one line */
  quotes: string[];
  /** strings that run over lines: what opens them and what closes them */
  longStrings?: [string, string][];
  /** a name that begins with a capital is a type */
  capitalTypes?: boolean;
  /** `'a` is a lifetime, `'a'` a character */
  lifetimes?: boolean;
  /** `r"…"` and `r#"…"#` take no escapes */
  rawStrings?: boolean;
  /** a name before `=` or `:` at the start of a line is a key */
  keys?: '=' | ':';
  /** the first word of a command is what is run */
  commands?: boolean;
  /** `$name` and `${name}` are variables */
  variables?: boolean;
  /** what begins an attribute or a decorator */
  attribute?: string;
};

const words = (text: string) => new Set(text.split(' '));
const none = new Set<string>();
const cComments: [string, string][] = [['/*', '*/']];

const rust: Language = {
  keywords: words('as async await break const continue crate dyn else enum extern fn for if impl in let loop match mod move mut pub ref return self Self static struct super trait type unsafe use where while macro_rules union'),
  literals: words('true false None Some Ok Err'),
  types: words('bool char str u8 u16 u32 u64 u128 usize i8 i16 i32 i64 i128 isize f32 f64 String Vec Option Result Box'),
  lineComments: ['//'], blockComments: cComments, nestedComments: true, quotes: ['"'], capitalTypes: true, lifetimes: true, rawStrings: true, attribute: '#',
};
const script: Language = {
  keywords: words('abstract as async await break case catch class const continue debugger declare default delete do else enum export extends finally for from function get if implements import in instanceof interface is keyof let namespace new of private protected public readonly return satisfies set static super switch this throw try type typeof var void while with yield'),
  literals: words('true false null undefined NaN Infinity'),
  types: words('any boolean never number object string symbol unknown bigint'),
  lineComments: ['//'], blockComments: cComments, quotes: ['"', "'"], longStrings: [['`', '`']], capitalTypes: true, attribute: '@',
};
const go: Language = {
  keywords: words('break case chan const continue default defer else fallthrough for func go goto if import interface map package range return select struct switch type var'),
  literals: words('true false nil iota'),
  types: words('bool byte complex64 complex128 error float32 float64 int int8 int16 int32 int64 rune string uint uint8 uint16 uint32 uint64 uintptr any'),
  lineComments: ['//'], blockComments: cComments, quotes: ['"', "'"], longStrings: [['`', '`']], capitalTypes: true,
};
const c: Language = {
  keywords: words('alignas alignof auto break case catch class const constexpr continue default delete do else enum explicit extern for friend goto if inline namespace new noexcept operator private protected public register return sizeof static struct switch template this throw try typedef typename union using virtual volatile while'),
  literals: words('true false NULL nullptr'),
  types: words('bool char double float int long short signed unsigned void size_t ssize_t int8_t int16_t int32_t int64_t uint8_t uint16_t uint32_t uint64_t'),
  lineComments: ['//'], blockComments: cComments, quotes: ['"', "'"],
};
const python: Language = {
  keywords: words('and as assert async await break class continue def del elif else except finally for from global if import in is lambda nonlocal not or pass raise return try while with yield match case'),
  literals: words('True False None'),
  types: words('int float str bytes bool list dict set tuple object'),
  lineComments: ['#'], blockComments: [], quotes: ['"', "'"], longStrings: [['"""', '"""'], ["'''", "'''"]], attribute: '@',
};
const shell: Language = {
  keywords: words('if then else elif fi for while until do done case esac in function select return exit export local readonly set unset shift source'),
  literals: words('true false'), types: none,
  lineComments: ['#'], blockComments: [], quotes: ['"', "'"], commands: true, variables: true,
};
const toml: Language = { keywords: none, literals: words('true false inf nan'), types: none, lineComments: ['#'], blockComments: [], quotes: ['"', "'"], longStrings: [['"""', '"""'], ["'''", "'''"]], keys: '=' };
const yaml: Language = { keywords: none, literals: words('true false null yes no on off ~'), types: none, lineComments: ['#'], blockComments: [], quotes: ['"', "'"], keys: ':' };
const json: Language = { keywords: none, literals: words('true false null'), types: none, lineComments: [], blockComments: [], quotes: ['"'], keys: ':' };
const css: Language = { keywords: words('important'), literals: none, types: none, lineComments: [], blockComments: cComments, quotes: ['"', "'"], attribute: '@' };
const sql: Language = {
  keywords: words('add all alter and as asc begin between by case check column commit constraint create default delete desc distinct drop else end exists foreign from group having if in index insert into is join key left like limit not null on or order primary references returning right rollback select set table then union unique update values view when where with'),
  literals: words('true false'), types: words('bigint boolean bytea date integer jsonb numeric serial smallint text timestamp timestamptz uuid varchar'),
  lineComments: ['--'], blockComments: cComments, quotes: ["'", '"'],
};

const byName: Record<string, Language> = {
  rust, rs: rust,
  ts: script, tsx: script, js: script, jsx: script, mjs: script, cjs: script, typescript: script, javascript: script,
  go, c, h: c, cc: c, cpp: c, cxx: c, hpp: c, 'c++': c,
  py: python, python,
  sh: shell, bash: shell, zsh: shell, shell, console: shell,
  toml, lock: toml, yaml, yml: yaml, json, jsonc: json, css, sql,
};
/** The language a fence names, or a file is in by its name; nothing where none is known. */
export function languageFor(name: string): Language | undefined {
  const lower = name.toLowerCase();
  const base = lower.split('/').at(-1) ?? '';
  if (base === 'dockerfile' || base === 'makefile' || base === '.gitignore' || base === '.gitattributes') return shell;
  return Object.hasOwn(byName, lower) ? byName[lower] : base.includes('.') && Object.hasOwn(byName, base.split('.').at(-1)!) ? byName[base.split('.').at(-1)!] : undefined;
}
