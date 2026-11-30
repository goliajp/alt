import { expect, test } from 'bun:test';
import { documentFromHash, documentHash, settingsPages } from './documents';
test('shared document addresses preserve exact repository, request and epoch and reject executable or extra input', () => {
  const review = { kind: 'review' as const, repository: 'one', actor: 'bob', request: 'request-1', epoch: '9007199254740993' };
  expect(documentFromHash(documentHash(review))).toEqual(review);
  expect(documentFromHash('#document=' + encodeURIComponent(JSON.stringify({ ...review, token:'secret' })))).toBeUndefined();
  expect(documentFromHash('#document=' + encodeURIComponent(JSON.stringify({ ...review, repository:'../other' })))).toBeUndefined();
  expect(documentFromHash('#document=%')).toBeUndefined();
  expect(documentFromHash('#document=' + encodeURIComponent(JSON.stringify({ kind:'script', src:'javascript:alert(1)' })))).toBeUndefined();
});
test('migration documents stay bound to their original repository and carry no credentials',()=>{
  const document={kind:'migration' as const,repository:'source'};
  expect(documentFromHash(documentHash(document))).toEqual(document);
  expect(documentFromHash(documentHash({...document,token:'secret'} as typeof document))).toBeUndefined();
});

test('delivery association shares bind the exact repository and delivery',()=>{
  const doc={kind:'deliveryLinks' as const,repository:'original',delivery:'a'.repeat(64)};
  expect(documentFromHash(documentHash(doc))).toEqual(doc);
  expect(documentFromHash(documentHash({...doc,delivery:'a'.repeat(63)}))).toBeUndefined();
  expect(documentFromHash(documentHash({...doc,peer:'https://arbitrary.test'} as typeof doc))).toBeUndefined();
});
test('an account has an address of its own by a login name or its id, and nothing else is one', () => {
  for (const name of ['alice', 'example-user', 'a1', `acct_${'0'.repeat(32)}`]) {
    expect(documentHash({ kind: 'account', name })).toBe(`#account/${name}`);
    expect(documentFromHash(`#account/${name}`)).toEqual({ kind: 'account', name });
  }
  for (const refused of ['#account/', '#account/Alice', '#account/a@example.com', '#account/a/b', '#account/a?b', `#account/${'a'.repeat(65)}`]) expect(documentFromHash(refused)).toBeUndefined();
});
test('each page of the settings has an address of its own that reads back as that page', () => {
  for (const page of settingsPages) {
    expect(documentHash({ kind: 'settings', page })).toBe(`#settings/${page}`);
    expect(documentFromHash(`#settings/${page}`)).toEqual({ kind: 'settings', page });
  }
  expect(documentFromHash('#settings')).toEqual({ kind: 'settings', page: 'account' });
  expect(documentFromHash('#document=' + encodeURIComponent(JSON.stringify({ kind: 'settings' })))).toEqual({ kind: 'settings', page: 'account' });
  for (const refused of ['#settings/', '#settings/other', '#settings/password/extra', '#settings/password?next=elsewhere']) expect(documentFromHash(refused)).toBeUndefined();
});
