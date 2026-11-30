import { expect, test } from 'bun:test';
import { languageFor } from './languages';
import { highlightLimit, highlightLineLimit, lex, work } from './lex';

/** how many characters the lexers looked at for a text: their loops count themselves, so this grows as their work does */
const cost = (text: string, name: string) => {
  work.steps = 0;
  const tokens = lex(text, languageFor(name)!);
  const steps = work.steps;
  expect(tokens.map(token => token.text).join('')).toBe(text);
  return steps;
};
/** `piece` over and over in lines short enough to be coloured, to about `length` characters */
const lines = (piece: string, length: number) => {
  const line = piece.repeat(Math.max(1, Math.floor((highlightLineLimit - 100) / piece.length)));
  return Array.from({ length: Math.ceil(length / (line.length + 1)) }, () => line).join('\n');
};
const names = ['rs', 'ts', 'py', 'go', 'c', 'java', 'kt', 'swift', 'sh', 'sql', 'toml', 'yaml', 'json', 'md', 'html', 'css', 'dockerfile', 'makefile'];
const pieces = ['"', "'", '`', '"""', "'''", '``` ', '` `` ', '/*', '*/ /* ', '<!--', '<!-- -->', '#[', '${', '`${', '`${`', '${a', '$(', 'r#"', "'a", '](', '[a](', '<a ', '<a b="', '<script>', '<style>', '</', '<![CDATA[', '&a', '&#', '@', '0e+', '1.', 'a-', './', '\\', '> ', '- ', '# ', '~~~ ', 'a:', 'a =', '-- ', '// '];

test('what a lexer looks at grows as the text does, whatever the text opens and leaves open', () => {
  for (const name of names) for (const piece of pieces) {
    const small = lines(piece, 5_000), large = lines(piece, 50_000);
    const steps = cost(large, name);
    expect(steps, `${name} ${piece}`).toBeLessThan(large.length * 6);
    // ten times the text is about ten times the work
    expect(steps, `${name} ${piece}`).toBeLessThan(cost(small, name) * 14);
  }
}, 30_000);
test('the same holds of what is left open over line ends', () => {
  for (const name of names) for (const piece of ['"\n', "'\n", '`\n', '"""\n', '/*\n', '<!--\n', '```\n', '` ``\n', '${\n', '`${\n', '<a\n', '<a b="\n', '<script>\n', '](\n', '#[\n', 'r#"\n', '\\\n', '\n']) {
    const large = piece.repeat(Math.floor(100_000 / piece.length));
    expect(cost(large, name), `${name} ${JSON.stringify(piece)}`).toBeLessThan(large.length * 6);
  }
});
test('runs of backticks that close nothing are each known to at one pass of their line', () => {
  const line = Array.from({ length: 80 }, (_, index) => '`'.repeat(index + 1)).join(' ');
  expect(line.length).toBeLessThanOrEqual(highlightLineLimit);
  const text = Array.from({ length: 20 }, () => line).join('\n');
  expect(cost(text, 'md')).toBeLessThan(text.length * 6);
});
test('a line past the bound is told as it is, and the lines around it as they are', () => {
  const long = `let a = "${'x'.repeat(highlightLineLimit)}";`;
  for (const name of ['rs', 'md', 'html']) {
    const tokens = lex(`${long}\n`, languageFor(name)!);
    expect(tokens).toEqual([{ kind: '', text: `${long}\n` }]);
  }
  expect(lex(`let a = 1;\n${long}\nlet b = 2;`, languageFor('rs')!).filter(token => token.kind).map(token => token.text)).toEqual(['let', '1', 'let', '2']);
  expect(lex(`# a\n${long}\n# b`, languageFor('md')!).filter(token => token.kind).map(token => token.text)).toEqual(['# a', '# b']);
  expect(lex(`<p>\n${long}\n<b>`, languageFor('html')!).filter(token => token.kind).map(token => token.text)).toEqual(['p', 'b']);
  const marked = `# \`a\` ${'x'.repeat(highlightLineLimit)}`;
  expect(lex(marked, languageFor('md')!)).toEqual([{ kind: '', text: marked }]);
  // one character fewer and it is told
  expect(lex(`let a = "${'x'.repeat(highlightLineLimit - 11)}";`, languageFor('rs')!)[0]).toEqual({ kind: 'keyword', text: 'let' });
  const minified = 'var a=1;'.repeat(50_000);
  expect(cost(minified, 'js')).toBeLessThan(highlightLineLimit * 2);
});
test('what began on a line above and ends in a line past the bound leaves the rest of that line as it is', () => {
  const rest = ` let a = 1; ${'x '.repeat(highlightLineLimit / 2)}`;
  const kinds = (text: string, name: string) => lex(text, languageFor(name)!).filter(token => token.kind).map(token => token.kind);
  expect(kinds(`/* a\nb */${rest}\nlet c = 2;`, 'rs')).toEqual(['comment', 'keyword', 'number']);
  expect(kinds(`let s = \`a\nb\`;${rest}\nlet c = 2;`, 'js')).toEqual(['keyword', 'string', 'keyword', 'number']);
  expect(kinds(`"""a\nb"""${rest}\nc = 2`, 'py')).toEqual(['string', 'number']);
  expect(kinds(`<!-- a\nb --><b c="d">${rest}\n<i>`, 'html')).toEqual(['comment', 'keyword']);
  // within the bound the rest of such a line is told
  expect(kinds('/* a\nb */ let a = 1;', 'rs')).toEqual(['comment', 'keyword', 'number']);
});
test('a text past the bound is told as it is', () => {
  expect(highlightLimit).toBe(512 * 1024);
  expect(highlightLineLimit).toBe(4000);
  const line = 'let a = 1;\n';
  const within = line.repeat(Math.floor(highlightLimit / line.length));
  expect(lex(within, languageFor('rs')!)[0]).toEqual({ kind: 'keyword', text: 'let' });
  const past = within + line.repeat(2);
  expect(past.length).toBeGreaterThan(highlightLimit);
  work.steps = 0;
  for (const name of ['rs', 'md', 'html']) expect(lex(past, languageFor(name)!)).toEqual([{ kind: '', text: past }]);
  expect(work.steps).toBe(0);
});
test('a template holds templates of its own to any depth, on a stack and not in calls', () => {
  const deep = `${'`${'.repeat(30_000)}1${'}`'.repeat(30_000)}`;
  const text = `const a = ${deep.slice(0, highlightLineLimit - 20)}`;
  expect(lex(text, languageFor('ts')!).length).toBeGreaterThan(1);
  const closed = `${'`${'.repeat(500)}1${'}`'.repeat(500)}; let b`;
  expect(lex(closed, languageFor('ts')!).filter(token => token.kind).map(token => token.kind)).toEqual(['string', 'keyword']);
});
