/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// The service worker that shows the push notifications of drops, which Firebase Cloud Messaging
// delivers to the push token that the app registered

self.addEventListener('push', (event) => {
    const message = event.data?.json() ?? {};
    const notification = message.notification ?? {};
    // The open app only refreshes its drops
    event.waitUntil(
        self.clients.matchAll({ type: 'window' }).then((clients) => {
            const visible = clients.filter((client) => client.visibilityState === 'visible');
            if (visible.length > 0) {
                for (const client of visible) client.postMessage({ type: 'drop' });
                return;
            }
            return self.registration.showNotification(notification.title ?? 'PlaatNotes', {
                body: notification.body,
                tag: notification.tag ?? message.data?.dropId,
                icon: '/assets/icon-192x192.png',
                data: { link: message.fcmOptions?.link ?? '/drops' },
            });
        }),
    );
});

self.addEventListener('notificationclick', (event) => {
    event.notification.close();
    const link = new URL(event.notification.data?.link ?? '/drops', self.location.origin).href;
    event.waitUntil(
        self.clients.matchAll({ type: 'window', includeUncontrolled: true }).then((clients) => {
            const client = clients.find((client) => client.url.startsWith(self.location.origin));
            if (!client) return self.clients.openWindow(link);
            // Only a page that the service worker controls can be navigated
            return client
                .navigate(link)
                .then((navigated) => (navigated ?? client).focus())
                .catch(() => self.clients.openWindow(link));
        }),
    );
});
