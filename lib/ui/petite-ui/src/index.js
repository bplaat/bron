/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// The petite-vue of the apps with their shared helpers

export { createApp, nextTick } from 'petite-vue';

// Polyfills for older webviews
const mediaQueryListPrototype = Object.getPrototypeOf(window.matchMedia('all'));
if (!mediaQueryListPrototype.addEventListener) {
    mediaQueryListPrototype.addEventListener = function (type, listener) {
        if (type === 'change') this.addListener(listener);
    };
}

if (!window.PointerEvent) {
    for (const type of ['down', 'move', 'up']) {
        window.addEventListener(`mouse${type}`, (event) => {
            const pointerEvent = new MouseEvent(`pointer${type}`, event);
            event.target.dispatchEvent(pointerEvent);
            if (pointerEvent.defaultPrevented) event.preventDefault();
        });
    }
}

if (!Object.fromEntries) {
    Object.fromEntries = (entries) => {
        const object = {};
        for (const [key, value] of entries) object[key] = value;
        return object;
    };
}

if (!navigator.clipboard) {
    Object.defineProperty(navigator, 'clipboard', {
        value: {
            writeText(text) {
                const textarea = document.createElement('textarea');
                textarea.value = text;
                textarea.style.position = 'fixed';
                textarea.style.opacity = '0';
                document.body.appendChild(textarea);
                textarea.select();
                const copied = document.execCommand('copy');
                textarea.remove();
                return copied ? Promise.resolve() : Promise.reject(new Error('Copy to the clipboard failed'));
            },
        },
    });
}

// The macOS windows hide their titlebar, so pages make room for the window buttons
export const isMacosBwebview = navigator.userAgent.includes('bwebview') && navigator.userAgent.includes('Macintosh');
if (isMacosBwebview) document.body.classList.add('is-bwebview-macos');

// Calls the app method of a native menu action, actions maps the menu item ids to method names
export function onMenuAction(app, actions) {
    window.ipc.on('menuAction', ({ action }) => {
        if (actions[action]) app[actions[action]]();
    });
}
