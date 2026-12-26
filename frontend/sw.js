// Shows the notifications that the server pushes. It keeps no files, so that a
// new version of the app is always the one that is loaded.
self.addEventListener('install', () => self.skipWaiting());
self.addEventListener('activate', e => e.waitUntil(self.clients.claim()));
self.addEventListener('push', e => {
  let news = {};
  try { news = e.data.json(); } catch {}
  e.waitUntil(self.registration.showNotification(news.title || 'Rustling Chains', {
    body: news.body || '',
    icon: '/icon-192.png',
    tag: news.tag,
    data: news.page || '',
  }));
});
self.addEventListener('notificationclick', e => {
  e.notification.close();
  const url = new URL('/' + e.notification.data, self.location.origin).href;
  e.waitUntil((async () => {
    for (const w of await self.clients.matchAll({ type: 'window' })) {
      if ('navigate' in w) {
        await w.navigate(url).catch(() => {});
        return w.focus();
      }
    }
    return self.clients.openWindow(url);
  })());
});
