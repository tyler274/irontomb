const root = self.registration.scope;
const installedUrl = `${root}__irontomb_installed`;
const metaName = `meta-irontomb:${root}`;

function assetUrls(html) {
  return Array.from(
    html.matchAll(/(?:href|src)=["']([^"']+\.(?:css|js|wasm))["']/g),
    match => new URL(match[1], root).href,
  ).sort();
}

function cacheName(assets) {
  return `irontomb:${root}:${assets.join('|')}`;
}

async function installedName() {
  const meta = await caches.open(metaName);
  const mark = await meta.match(installedUrl);
  if (!mark) return null;
  const name = await mark.text();
  if (!name.startsWith(`irontomb:${root}:`) || !(await caches.keys()).includes(name)) return null;
  const cache = await caches.open(name);
  return await cache.match(root) ? name : null;
}

async function activeCache() {
  const name = await installedName();
  if (name) return caches.open(name);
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
  const name = cacheName(assets);
  const cache = await caches.open(name);
  await cache.addAll(assets);
  await cache.put(root, response);
  const meta = await caches.open(metaName);
  await meta.put(installedUrl, new Response(name));
  await self.skipWaiting();
})()));

self.addEventListener('activate', event => event.waitUntil((async () => {
  const keep = await installedName();
  for (const key of await caches.keys()) {
    if (!key.startsWith('irontomb:')) continue;
    if (keep && key === keep) continue;
    const cache = await caches.open(key);
    const cached = await cache.match(root);
    if (!cached) {
      await caches.delete(key);
      continue;
    }
    const assets = [...new Set(assetUrls(await cached.text()))];
    if (keep || key !== cacheName(assets) || !key.startsWith(`irontomb:${root}:`)) {
      await caches.delete(key);
    }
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
