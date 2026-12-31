/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { defineConfig, devices } from '@playwright/test';

// serve-e2e listens on a free port, which the webServer wait below reads from its output
const boundPort = process.env.PLAATNOTES_TEST_PORT;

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
        // Setup projects - run before test projects that depend on them
        {
            name: 'setup-normal',
            testMatch: /auth-normal\.setup\.ts/,
        },
        {
            name: 'setup-admin',
            testMatch: /auth-admin\.setup\.ts/,
        },

        // Unauthenticated tests (auth flows)
        {
            name: 'auth',
            testMatch: ['**/auth.spec.ts'],
            use: { ...devices['Desktop Chrome'] },
        },

        // Normal user tests
        {
            name: 'normal',
            testMatch: [
                '**/home.spec.ts',
                '**/notes.spec.ts',
                '**/archive.spec.ts',
                '**/trash.spec.ts',
                '**/settings.spec.ts',
                '**/keep.spec.ts',
                '**/drops.spec.ts',
            ],
            use: {
                ...devices['Desktop Chrome'],
                storageState: 'playwright/.auth/normal.json',
            },
            dependencies: ['setup-normal'],
        },

        // Admin user tests
        {
            name: 'admin',
            testMatch: ['**/admin.spec.ts'],
            use: {
                ...devices['Desktop Chrome'],
                storageState: 'playwright/.auth/admin.json',
            },
            dependencies: ['setup-admin'],
        },
    ],
    webServer: {
        // The server cargo xtask check-e2e built, as cargo run waits for other cargo commands to finish
        command: process.env.PLAATNOTES_SERVER
            ? `"${process.env.PLAATNOTES_SERVER}" serve-e2e`
            : 'cargo run --locked -- serve-e2e',
        cwd: '..',
        wait: {
            stdout: /Server is listening on: http:\/\/localhost:(?<plaatnotes_test_port>\d+)\//,
        },
    },
});
