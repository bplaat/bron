/*
 * Copyright (c) 2027 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { defineConfig } from 'vite';

// The Vite config of a petite-vue app in a bwebview. Windows XP falls back to MiniBlink, a Chromium
// 49 without module scripts, so the app is one classic script for that browser
export function defineBwebviewConfig() {
    return defineConfig({
        build: {
            target: 'chrome49',
            modulePreload: false,
            cssCodeSplit: false,
            rolldownOptions: {
                output: { format: 'iife' },
            },
        },
        plugins: [
            {
                name: 'bwebview-classic-script',
                enforce: 'post',
                transformIndexHtml(html) {
                    return html
                        .replace(/<script type="module" crossorigin/g, '<script defer')
                        .replace(/ crossorigin/g, '');
                },
            },
        ],
    });
}
