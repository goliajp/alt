import { expect, test } from 'bun:test';
import { closeDocuments, documentKey, documentFromHash, documentHash, moveDocument, openDocument, settingsPages, treeAfter, treeBack, treeCursors, treeForward } from './documents';
test('documents preserve their original repository when the resource selector changes', () => {
  const first = openDocument([], { kind: 'blob', repository: 'one', oid: 'abc', path: 'readme', commit: 'c', at: '' });
  const second = openDocument(first.documents, { kind: 'blob', repository: 'two', oid: 'abc', path: 'readme', commit: 'c', at: '' });
  expect(second.documents).toHaveLength(2);
  expect(second.documents[0].document).toEqual({ kind: 'blob', repository: 'one', oid: 'abc', path: 'readme', commit: 'c', at: '' });
  expect(openDocument(second.documents, first.documents[0].document).documents).toBe(second.documents);
  expect(closeDocuments(second.documents, second.key, [second.key]).active).toBe(first.key);
  expect(moveDocument(second.documents, first.key, 1)[1].key).toBe(first.key);
});
test('paths and request identities cannot collide through delimiters or epochs', () => {
  expect(documentKey({ kind: 'blob', repository: 'a:b', oid: 'c', path: 'd', commit: 'e', at: '' })).not.toBe(documentKey({ kind: 'blob', repository: 'a', oid: 'b:c', path: 'd', commit: 'e', at: '' }));
  expect(documentKey({ kind: 'review', repository: 'r', actor: 'a', request: 'q', epoch: '1' })).not.toBe(documentKey({ kind: 'review', repository: 'r', actor: 'a', request: 'q', epoch: '2' }));
});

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
  expect(documentKey(document)).not.toBe(documentKey({...document,repository:'target'}));
});

test('delivery association shares bind the exact repository and delivery',()=>{
  const doc={kind:'deliveryLinks' as const,repository:'original',delivery:'a'.repeat(64)};
  expect(documentFromHash(documentHash(doc))).toEqual(doc);
  expect(documentFromHash(documentHash({...doc,delivery:'a'.repeat(63)}))).toBeUndefined();
  expect(documentFromHash(documentHash({...doc,peer:'https://arbitrary.test'} as typeof doc))).toBeUndefined();
});
test('the pages of a directory are turned on and back, and another directory begins at its first page', () => {
  const first = treeCursors({ directory: 'c/src', cursors: [''] }, 'c/src');
  expect(treeAfter(first)).toBeUndefined();
  const second = treeForward(first, '500');
  const third = treeForward(second, '1000');
  expect([treeAfter(second), treeAfter(third)]).toEqual(['500', '1000']);
  expect(treeBack(third)).toEqual(second);
  expect(treeAfter(treeBack(second))).toBeUndefined();
  expect(treeBack(first)).toEqual(first);
  const paging = { directory: 'c/src', cursors: third };
  expect(treeCursors(paging, 'c/src')).toBe(third);
  expect(treeCursors(paging, 'c/docs')).toEqual(['']);
});
test('an account has an address of its own by a login name or its id, and nothing else is one', () => {
  for (const name of ['alice', 'example-user', 'a1', `acct_${'0'.repeat(32)}`]) {
    expect(documentHash({ kind: 'account', name })).toBe(`#account/${name}`);
    expect(documentFromHash(`#account/${name}`)).toEqual({ kind: 'account', name });
  }
  for (const refused of ['#account/', '#account/Alice', '#account/a@example.com', '#account/a/b', '#account/a?b', `#account/${'a'.repeat(65)}`]) expect(documentFromHash(refused)).toBeUndefined();
  expect(documentKey({ kind: 'account', name: 'alice' })).not.toBe(documentKey({ kind: 'account', name: 'bob' }));
});
test('each page of the settings has an address of its own that reads back as that page', () => {
  for (const page of settingsPages) {
    expect(documentHash({ kind: 'settings', page })).toBe(`#settings/${page}`);
    expect(documentFromHash(`#settings/${page}`)).toEqual({ kind: 'settings', page });
  }
  expect(documentFromHash('#settings')).toEqual({ kind: 'settings', page: 'account' });
  expect(documentFromHash('#document=' + encodeURIComponent(JSON.stringify({ kind: 'settings' })))).toEqual({ kind: 'settings', page: 'account' });
  for (const refused of ['#settings/', '#settings/other', '#settings/password/extra', '#settings/password?next=elsewhere']) expect(documentFromHash(refused)).toBeUndefined();
  // turning to another page of the settings shows it in the tab that is open
  const first = openDocument([], { kind: 'settings', page: 'emails' });
  const turned = openDocument(first.documents, { kind: 'settings', page: 'tokens' });
  expect(turned.key).toBe(first.key);
  expect(turned.documents).toEqual([{ key: first.key, document: { kind: 'settings', page: 'tokens' } }]);
  expect(openDocument(turned.documents, { kind: 'settings', page: 'tokens' }).documents).toBe(turned.documents);
});
