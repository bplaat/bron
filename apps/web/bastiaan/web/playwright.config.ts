/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { defineConfig, devices } from '@playwright/test';

// Vite listens on a free port, which the webServer wait below reads from its output
const boundPort = process.env.BASTIAAN_TEST_PORT;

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
            // WebGPU without a GPU too, with SwiftShader
            use: { ...devices['Desktop Chrome'], launchOptions: { args: ['--enable-unsafe-webgpu'] } },
        },
        {
            name: 'firefox',
            use: { ...devices['Desktop Firefox'] },
            // FIXME: Re-enable Firefox on macOS once its startup hang is fixed upstream.
            // https://github.com/microsoft/playwright/issues/42082
            testIgnore: process.platform === 'darwin' ? '**/*' : undefined,
        },
        { name: 'webkit', use: { ...devices['Desktop Safari'] } },
    ],
    webServer: {
        command: `npm run dev -- --host 127.0.0.1 --port 0`,
        wait: {
            stdout: /Local:\s+http:\/\/127\.0\.0\.1:(?<bastiaan_test_port>\d+)\//,
        },
    },
});
