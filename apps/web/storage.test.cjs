const {test} = require('node:test');
const assert = require('node:assert/strict');
const vm = require('node:vm');
const fs = require('node:fs');
const adapter = fs.readFileSync(`${__dirname}/storage.js`, 'utf8');

test('desktop uses the exact loaded snapshot for optimistic saves', async () => {
  const calls = [];
  const window = {__TAURI_INTERNALS__: {async invoke(name, args) {
    calls.push([name, args?.json, args?.expected]);
    if (name === 'load_board') return 'original';
  }}};
  vm.runInNewContext(adapter, {window});
  await window.irontomb.save('edited', await window.irontomb.load());
  assert.deepEqual(calls, [['load_board', undefined, undefined], ['save_board', 'edited', 'original']]);
});

test('browser rejects stale writes without replacing newer data', async () => {
  let stored;
  const db = {transaction() {
    const read = {};
    const tx = {
      objectStore: () => ({get: () => read, put: value => { stored = value; }}),
      abort: () => tx.onabort(),
    };
    queueMicrotask(() => {
      read.result = stored;
      read.onsuccess();
      tx.oncomplete();
    });
    return tx;
  }};
  const indexedDB = {open() {
    const request = {result: db};
    queueMicrotask(() => request.onsuccess());
    return request;
  }};
  const window = {};
  vm.runInNewContext(adapter, {window, indexedDB, navigator: {}});
  const board = window.irontomb;
  assert.equal(await board.load(), '');
  await board.save('first', '');
  await board.save('second', 'first');
  await assert.rejects(board.save('stale', 'first'), /changed elsewhere/);
  assert.equal(await board.load(), 'second');
});
