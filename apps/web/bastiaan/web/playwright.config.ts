/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { mkdirSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { defineConfig, devices } from '@playwright/test';

// FIXME: macOS 27 denies Firefox its ~/Library/Application Support/Firefox folder, which it reads
// even with its own profile, so it gets a reused stand-in home there.
// https://github.com/microsoft/playwright/issues/42768
const firefoxHome = join(tmpdir(), 'playwright-firefox-home');
if (process.platform === 'darwin') mkdirSync(firefoxHome, { recursive: true });

// Vite listens on a free port, which the webServer wait below reads from its output
const boundPort = process.env.BASTIAAN_TEST_PORT;

// Tests stay silent: Chromium and Firefox mute what pages play, WebKit has no switch for it
const muteChromium = ['--mute-audio'];
const muteFirefox = { 'media.volume_scale': '0.0' };

export default defineConfig({
    testDir: './e2e',
    fullyParallel: true,
    forbidOnly: !!process.env.CI,
    retries: process.env.CI ? 1 : 0,
    workers: process.env.CI ? 1 : undefined,
    reporter: process.env.CI ? [['list'], ['junit', { outputFile: 'test-results/junit.xml' }]] : 'list',
    expect: {
        timeout: 10_000,
    },
    use: {
        baseURL: boundPort ? `http://127.0.0.1:${boundPort}/` : undefined,
        trace: 'on-first-retry',
    },
    projects: [
        {
            name: 'chromium',
            // On macOS the full Chromium renders on the GPU, ten times faster than its headless shell,
            // elsewhere WebGPU runs without a GPU too, with SwiftShader
            use: {
                ...devices['Desktop Chrome'],
                channel: process.platform === 'darwin' ? 'chromium' : undefined,
                launchOptions: { args: ['--enable-unsafe-webgpu', ...muteChromium] },
            },
        },
        {
            name: 'firefox',
            use: {
                ...devices['Desktop Firefox'],
                launchOptions: {
                    firefoxUserPrefs: muteFirefox,
                    env: process.platform === 'darwin' ? { ...process.env, CFFIXED_USER_HOME: firefoxHome } : undefined,
                },
            },
        },
        { name: 'webkit', use: { ...devices['Desktop Safari'] } },
    ],
    webServer: {
        // Next to a dev server of the project too, as this one listens on a free port
        command: `npm run dev -- --host 127.0.0.1 --port 0 --bypass-lock`,
        env: { BASTIAAN_TEST: '1' },
        wait: {
            stdout: /Local:\s+http:\/\/127\.0\.0\.1:(?<bastiaan_test_port>\d+)\//,
        },
    },
});
