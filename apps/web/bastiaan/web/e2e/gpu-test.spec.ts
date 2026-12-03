/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// The conformance test of the paravirtualized graphics adapter (winxp-image/guest/src/bin/v86gputest) in a browser,
// on the disk winxp-image/gpu-test.mjs prepares and names in GPU_TEST_DISK; skipped without one

import fs from 'node:fs';
import path from 'node:path';
import zlib from 'node:zlib';
import { expect, test } from '@playwright/test';
import type { GpuTest } from './gpu-test-result.ts';

declare global {
    interface Window {
        gpuTest?: GpuTest;
    }
}

const TIMEOUT_MINUTES = 20;
const disk = process.env.GPU_TEST_DISK;
// The folder for the recorded Direct3D commands, see gpu-test.mjs --capture
const captures = process.env.GPU_TEST_CAPTURES;

test('the display driver passes its conformance test', async ({ page }, testInfo) => {
    test.skip(!disk, 'run by winxp-image/gpu-test.mjs');
    test.setTimeout((TIMEOUT_MINUTES + 1) * 60 * 1000);
    page.on('console', (message) => console.log(message.text()));
    await page.goto(`e2e/gpu-test.html?disk=${encodeURIComponent(disk!)}&size=${fs.statSync(disk!).size}`);
    const result = await page
        .waitForFunction(() => window.gpuTest?.done, null, { timeout: TIMEOUT_MINUTES * 60 * 1000, polling: 1000 })
        .then(() => page.evaluate(() => window.gpuTest!))
        .finally(async () => testInfo.attach('screen', { body: await page.screenshot(), contentType: 'image/png' }));
    if (captures)
        for (const { name, json } of result.captures)
            fs.writeFileSync(path.join(captures, `${name}.json.gz`), zlib.gzipSync(json));
    const { passed, failed, commands, declined, presentCount, directAvailable } = result.done!;
    console.log(
        `${passed} passed, ${failed} failed, ${commands} display commands of which ${declined} declined, ${presentCount} direct presents`,
    );
    expect(failed, 'failed guest cases').toBe(0);
    expect(result.failedChecks, 'pictures that show something else').toEqual([]);
    expect(presentCount > 0, 'GPU presentation use matches backend support').toBe(directAvailable);
});
