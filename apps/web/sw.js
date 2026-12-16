// Trunk fingerprints the JS, WASM and CSS links in the generated document.
const root = self.registration.scope;
const name = `irontomb:${root}`;
self.addEventListener('install', event => event.waitUntil((async () => {
  const response = await fetch(root, {cache: 'reload'});
  if (!response.ok) throw new Error('Board unavailable');
  const html = await response.clone().text();
  const assets = Array.from(html.matchAll(/(?:href|src)=["']([^"']+\.(?:css|js|wasm))["']/g), m => new URL(m[1], root).href);
  const cache = await caches.open(name);
  await cache.addAll([...new Set(assets)]);
  await cache.put(root, response);
})()));
self.addEventListener('activate', event => event.waitUntil(self.clients.claim()));
self.addEventListener('fetch', event => {
  const req = event.request;
  if (req.method !== 'GET' || !req.url.startsWith(root)) return;
  event.respondWith((async () => {
    const cache = await caches.open(name);
    const key = req.mode === 'navigate' ? root : req;
    try {
      const response = await fetch(req);
      if (response.ok) await cache.put(key, response.clone());
      return response;
    } catch {
      return await cache.match(key) ?? Response.error();
    }
  })());
});
