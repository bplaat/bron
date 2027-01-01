/*
 * Copyright (c) 2026-2027 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import en from './i18n/en.json';
import nl from './i18n/nl.json';

// The translations of the account pages, spread them in the translations of the app
export const accountTranslations = { en, nl };

export * from './auth.ts';
export * from './auth-layout.tsx';
export * from './config.ts';
export * from './pages/account.tsx';
export * from './pages/forgot-password.tsx';
export * from './pages/login.tsx';
export * from './pages/oidc-callback.tsx';
export * from './pages/reset-password.tsx';
export * from './pages/sessions.tsx';
export * from './pages/users.tsx';
export * from './types.ts';
export * from './users.ts';
