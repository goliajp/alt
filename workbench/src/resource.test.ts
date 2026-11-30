import { expect, test } from 'bun:test';
import { ApiError } from './api';
import { kindOf } from './resource';

test('a 503 is said to have waited its turn only where the page did wait and ask again', () => {
  const told = (after: number | null) => kindOf(new ApiError(503, 'request', false, '', after));
  expect([told(1), told(2), told(10)]).toEqual(['busy', 'busy', 'busy']);
  // asked for once: a longer wait than a page waits by itself, or none said
  expect([told(60), told(11), told(null)]).toEqual(['unavailable', 'unavailable', 'unavailable']);
  expect([401, 403, 404, 409, 0, 500].map(status => kindOf(new ApiError(status, 'request', false)))).toEqual(['expired', 'denied', 'missing', 'missing', 'offline', 'failed']);
});
