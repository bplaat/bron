/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { readFileSync } from 'node:fs';
import preact from '@preact/preset-vite';
import { defineConfig } from 'vite';

const { version } = JSON.parse(readFileSync('./package.json', 'utf-8'));

export default defineConfig({
    base: '/plaatui/',
    plugins: [preact()],
    define: {
        __APP_VERSION__: JSON.stringify(version),
    },
    // The e2e server reloads no pages when files change under running tests
    server: { watch: process.env.PLAATUI_TEST ? null : undefined },
});
