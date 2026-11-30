import { expect, test } from 'bun:test';
import { createElement, Fragment } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { byteChar, codePoint, displayedParts, hasInvisible, shownBytes, visibleParts } from './invisible';

test('characters that reorder or hide text are told apart from the text around them', () => {
  expect(visibleParts('plain text, 中文, émoji 👩‍💻')).toEqual(['plain text, 中文, émoji 👩‍💻']);
  expect(visibleParts('if (admin‮ ⁦// check⁩ ⁦) {')).toEqual(['if (admin', 0x202e, ' ', 0x2066, '// check', 0x2069, ' ', 0x2066, ') {']);
  expect(visibleParts('​start and end﻿')).toEqual([0x200b, 'start and end', 0xfeff]);
  expect(visibleParts('‪‫‬‭‮')).toEqual([0x202a, 0x202b, 0x202c, 0x202d, 0x202e]);
  expect(visibleParts('')).toEqual(['']);
  for (const code of [0x061c, 0x200b, 0x200e, 0x200f, 0x202a, 0x202b, 0x202c, 0x202d, 0x202e, 0x2060, 0x2066, 0x2067, 0x2068, 0x2069, 0xfeff]) expect(hasInvisible(`a${String.fromCharCode(code)}b`)).toBe(true);
  // a joiner inside an emoji and a soft hyphen are part of ordinary text
  for (const code of [0x200d, 0x00ad, 0x00a0, 0x3000]) expect(hasInvisible(`a${String.fromCharCode(code)}b`)).toBe(false);
  expect(hasInvisible('a‮b')).toBe(true);
  expect(hasInvisible('a‮b')).toBe(true);
  expect(codePoint(0x202e)).toBe('U+202E');
  expect(codePoint(0x61c)).toBe('U+061C');
});
test('what the service wrote out by its number or its byte is told apart as the character itself is', () => {
  expect(displayedParts('fix: guard the \\u{202e}admin check\\u{202c}')).toEqual(['fix: guard the ', 0x202e, 'admin check', 0x202c]);
  expect(displayedParts('Evil\\u{202e}retirW')).toEqual(visibleParts('Evil‮retirW'));
  expect(displayedParts('caf\\xe9.txt')).toEqual(['caf', { byte: 0xe9 }, '.txt']);
  // a backslash that was written is one backslash, and what follows it is not read as a number
  expect(displayedParts('a\\\\u{202e}b\\\\')).toEqual(['a\\u{202e}b\\']);
  expect(displayedParts('tab\\there\\n')).toEqual(['tab', 9, 'here', 10]);
  expect(displayedParts('zero​width and \\q \\u{zz}')).toEqual(['zero', 0x200b, 'width and \\q \\u{zz}']);
  expect(displayedParts('')).toEqual([]);
});
test('a byte that is no text is drawn as the byte it is, and a character a file has is never taken for one', () => {
  const drawn = (text: string) => renderToStaticMarkup(createElement(Fragment, null, shownBytes(text)));
  expect(drawn(`-caf${byteChar(0xe8)}`)).toBe('-caf<span class="ctl" role="img" aria-label="\\xe8" data-byte="true">\\xe8</span>');
  expect(drawn(`+caf${byteChar(0xe8)}`)).not.toBe(drawn(`+caf${byteChar(0xe9)}`));
  expect(drawn(`${byteChar(0x80)}a${byteChar(0xff)}\u202e`)).toBe('<span class="ctl" role="img" aria-label="\\x80" data-byte="true">\\x80</span>a<span class="ctl" role="img" aria-label="\\xff" data-byte="true">\\xff</span><span class="ctl" role="img" aria-label="U+202E RIGHT-TO-LEFT OVERRIDE" title="RIGHT-TO-LEFT OVERRIDE">U+202E</span>');
  // the characters a byte was once written as, and the one that holds its place, are what a file has where no byte is told of
  for (const text of ['caf\uf7e9', '\uf780\uf7ff', 'caf\ufffd', 'plain', '']) expect(drawn(text)).toBe(text);
  expect(drawn('caf\uf7e9')).not.toBe(drawn(`caf${byteChar(0xe9)}`));
  // the half of a pair that belongs to a character before it is that character
  expect(drawn(`\u{1f600}\u{10080}${byteChar(0x80)}`)).toBe('\u{1f600}\u{10080}<span class="ctl" role="img" aria-label="\\x80" data-byte="true">\\x80</span>');
});
