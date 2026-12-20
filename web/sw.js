const root = self.registration.scope;

function assetUrls(html) {
  return Array.from(
    html.matchAll(/(?:href|src)=["']([^"']+\.(?:css|js|wasm))["']/g),
    match => new URL(match[1], root).href,
  ).sort();
}

function cacheName(assets) {
  return `irontomb:${root}:${assets.join('|')}`;
}

async function activeCache() {
  const keys = await caches.keys();
  for (const key of keys) {
    if (!key.startsWith(`irontomb:${root}:`)) continue;
    const cache = await caches.open(key);
    if (await cache.match(root)) return cache;
  }
  return caches.open(`irontomb:${root}:`);
}

self.addEventListener('install', event => event.waitUntil((async () => {
  const response = await fetch(root, {cache: 'reload'});
  if (!response.ok) throw new Error('Board unavailable');
  const html = await response.clone().text();
  const assets = [...new Set(assetUrls(html))];
  const cache = await caches.open(cacheName(assets));
  await cache.addAll(assets);
  await cache.put(root, response);
  await self.skipWaiting();
})()));

self.addEventListener('activate', event => event.waitUntil((async () => {
  const keys = await caches.keys();
  const live = [];
  for (const key of keys) {
    if (!key.startsWith('irontomb:')) continue;
    const cache = await caches.open(key);
    const cached = await cache.match(root);
    if (!cached) {
      await caches.delete(key);
      continue;
    }
    const assets = [...new Set(assetUrls(await cached.text()))];
    if (key === cacheName(assets) && key.startsWith(`irontomb:${root}:`)) live.push(key);
    else await caches.delete(key);
  }
  if (live.length > 1) {
    live.sort();
    await Promise.all(live.slice(0, -1).map(key => caches.delete(key)));
  }
  await self.clients.claim();
})()));

self.addEventListener('fetch', event => {
  const req = event.request;
  if (req.method !== 'GET' || !req.url.startsWith(root)) return;
  event.respondWith((async () => {
    const cache = await activeCache();
    const key = req.mode === 'navigate' ? root : req;
    try {
      const response = await fetch(req);
      if (response.ok) {
        await cache.put(key, response.clone());
        return response;
      }
      if (req.mode === 'navigate') return await cache.match(root) ?? response;
      return response;
    } catch {
      return await cache.match(key) ?? Response.error();
    }
  })());
});
