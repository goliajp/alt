import { expect, test } from 'bun:test';
import { codePoint, hasInvisible, visibleParts } from './invisible';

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
