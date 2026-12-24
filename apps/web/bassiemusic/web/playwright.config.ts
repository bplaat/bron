/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { defineConfig, devices } from '@playwright/test';

// serve-e2e listens on a free port, which the webServer wait below reads from its output
const boundPort = process.env.BASSIEMUSIC_TEST_PORT;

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
        // Tests stay silent
        launchOptions: { args: ['--mute-audio'] },
        baseURL: boundPort ? `http://127.0.0.1:${boundPort}/` : undefined,
        trace: 'on-first-retry',
    },
    projects: [
        {
            name: 'setup',
            testMatch: 'auth-admin.setup.ts',
        },
        {
            name: 'auth',
            testMatch: 'auth.spec.ts',
            use: { ...devices['Desktop Chrome'] },
        },
        {
            name: 'desktop',
            testIgnore: ['auth.spec.ts', 'phone.spec.ts'],
            use: { ...devices['Desktop Chrome'] },
            dependencies: ['setup'],
        },
        {
            name: 'phone',
            testMatch: 'phone.spec.ts',
            use: { ...devices['Pixel 7'] },
            dependencies: ['setup'],
        },
    ],
    webServer: {
        // The server cargo xtask check-e2e built, as cargo run waits for other cargo commands to finish
        command: process.env.BASSIEMUSIC_SERVER
            ? `"${process.env.BASSIEMUSIC_SERVER}" serve-e2e`
            : 'cargo run --locked -- serve-e2e',
        cwd: '..',
        wait: {
            stdout: /Server is listening on: http:\/\/localhost:(?<bassiemusic_test_port>\d+)\//,
        },
    },
});
