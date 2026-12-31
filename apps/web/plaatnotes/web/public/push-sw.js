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
    // The open app refreshes its drops itself
    event.waitUntil(
        self.clients.matchAll({ type: 'window' }).then((clients) => {
            if (clients.some((client) => client.visibilityState === 'visible')) return;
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
            if (client) return client.navigate(link).then((client) => client?.focus());
            return self.clients.openWindow(link);
        }),
    );
});
