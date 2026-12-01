/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// The backends the render tests run on, and render.html opened on one of them

import type { Page } from '@playwright/test';
import type { D3dPage } from './render-target.ts';

declare global {
    interface Window {
        d3d?: D3dPage;
    }
}

export const BACKENDS = ['WebGPU', 'WebGL2'];

// Opens render.html on a backend, its name or null when the browser has none of that kind
export async function open(page: Page, backend: string) {
    await page.goto(`e2e/render.html?backend=${backend}`);
    await page.waitForFunction(() => window.d3d);
    return page.evaluate(() => window.d3d!.backend);
}
