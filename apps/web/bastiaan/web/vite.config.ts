/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { defineConfig } from 'vite';

// The LAN relay of the server (cargo run --release -p bastiaan) next to the page, like in production
const proxy = { '/relay': { target: 'ws://127.0.0.1:8080', ws: true } };

export default defineConfig({
    base: './',
    build: {
        outDir: 'dist',
    },
    // The e2e server reloads no pages when files change under running tests
    server: { proxy, watch: process.env.BASTIAAN_TEST ? null : undefined },
    preview: { proxy },
});
