(() => {
  const desktop = window.__TAURI_INTERNALS__;
  let database;
  function open() {
    return database ??= new Promise((resolve, reject) => {
      const request = indexedDB.open('irontomb', 1);
      request.onupgradeneeded = () => request.result.createObjectStore('boards');
      request.onerror = () => reject(request.error);
      request.onsuccess = () => resolve(request.result);
    });
  }

  // Compare and replace in the same transaction, including across browser tabs.
  async function transact(json, expected) {
    const db = await open();
    return new Promise((resolve, reject) => {
      const tx = db.transaction('boards', json === undefined ? 'readonly' : 'readwrite');
      const store = tx.objectStore('boards');
      const request = store.get('main');
      let previous;
      tx.onabort = () => reject(tx.error ?? new Error('Board changed elsewhere. Reload before saving.'));
      tx.oncomplete = () => resolve(previous);
      request.onsuccess = () => {
        previous = request.result ?? '';
        if (json === undefined) return;
        if (previous !== expected) return tx.abort();
        store.put(json, 'main');
      };
    });
  }

  window.irontomb = {
    load: () => desktop ? desktop.invoke('load_board') : transact(),
    save: (json, expected) => desktop ? desktop.invoke('save_board', {json, expected}) : transact(json, expected),
    backup(json) {
      const link = document.createElement('a');
      link.href = URL.createObjectURL(new Blob([json], {type: 'application/json'}));
      link.download = `irontomb-${new Date().toISOString().slice(0, 10)}.json`;
      link.click();
      setTimeout(() => URL.revokeObjectURL(link.href), 30000);
    },
    restore() {
      return new Promise((resolve, reject) => {
        const input = document.createElement('input');
        input.type = 'file';
        input.accept = '.json,application/json';
        input.oncancel = () => resolve(null);
        input.onchange = async () => {
          try { resolve(await input.files[0].text()); } catch (error) { reject(error); }
        };
        input.click();
      });
    },
    editor(open) {
      const dialog = document.querySelector('dialog');
      if (open) dialog.showModal(); else dialog.close();
    },
    confirmRestore: () => confirm('Replace this board with the backup? All current work items will be replaced.'),
  };
  if (!desktop && 'serviceWorker' in navigator && window.isSecureContext) {
    navigator.serviceWorker.register('./sw.js').catch(console.warn);
  }
})();
