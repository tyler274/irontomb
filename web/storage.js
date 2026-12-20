(() => {
  const desktop = window.__TAURI_INTERNALS__;
  const FORBIDDEN = ['token', 'api_key', 'secret', 'password', 'authorization'];
  let database;

  function forbidden(value) {
    if (!value || typeof value !== 'object') return false;
    if (Array.isArray(value)) return value.some(forbidden);
    for (const [key, child] of Object.entries(value)) {
      if (FORBIDDEN.includes(key.toLowerCase())) return true;
      if (forbidden(child)) return true;
    }
    return false;
  }

  function connector(value) {
    if (!value || typeof value !== 'object') return false;
    if (Array.isArray(value)) return value.some(connector);
    const keys = Object.keys(value);
    if (keys.includes('entities') && keys.includes('ids')) return true;
    if (keys.includes('pages') && keys.includes('sha256')) return true;
    if (keys.includes('kind') && keys.includes('page') && keys.includes('owner')) return true;
    return Object.values(value).some(connector);
  }

  function rejectArtifact(text) {
    if (typeof text !== 'string' || !text) return;
    let parsed;
    try { parsed = JSON.parse(text); } catch { return; }
    if (forbidden(parsed)) throw new Error('Credential-bearing artifact rejected.');
    if (connector(parsed)) throw new Error('Connector snapshot rejected.');
  }

  function open() {
    return database ??= new Promise((resolve, reject) => {
      const request = indexedDB.open('irontomb', 1);
      request.onupgradeneeded = () => request.result.createObjectStore('boards');
      request.onerror = () => reject(request.error);
      request.onsuccess = () => resolve(request.result);
    });
  }

  async function transact(json, expected) {
    if (json !== undefined) rejectArtifact(json);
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
    load: async () => {
      const raw = desktop ? await desktop.invoke('load_board') : await transact();
      if (raw) rejectArtifact(raw);
      return raw;
    },
    save: (json, expected) => desktop ? desktop.invoke('save_board', {json, expected}) : transact(json, expected),
    backup(json) {
      rejectArtifact(json);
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
          try {
            const text = await input.files[0].text();
            rejectArtifact(text);
            resolve(text);
          } catch (error) { reject(error); }
        };
        input.click();
      });
    },
    rejectArtifact,
  };

  if (!desktop && 'serviceWorker' in navigator && window.isSecureContext) {
    const root = new URL('.', document.baseURI);
    navigator.serviceWorker.register(new URL('sw.js', root), {scope: root.pathname}).catch(console.warn);
  }
})();
