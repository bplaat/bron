/*
 * Copyright (c) 2026-2027 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { type Report } from 'plaatui';

export interface AccountConfig {
    // Name of the app, shown on the login pages
    name: string;
    // The translations of the app, which include `accountTranslations`
    i18n: {
        t: (key: string, ...args: string[]) => string;
        errorText: (report: Report | null | undefined, field: string) => string | undefined;
        formatDate: (date: string) => string;
    };
    // Link that the native app opens to collect an OIDC login it started in the browser
    appLoginUrl?: string;
}

let config: AccountConfig | undefined;

// Configure the account pages once, before rendering the app
export function configureAccount(value: AccountConfig) {
    config = value;
}

export function accountConfig(): AccountConfig {
    if (!config) throw new Error('configureAccount must be called before the account pages are used');
    return config;
}
