/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { type ComponentChildren } from 'preact';
import { t } from '../services/i18n.service.ts';
import './auth-layout.css';

export function AuthLayout({ children }: { children: ComponentChildren }) {
    return (
        <div class="login">
            <div class="login-header">
                <img src="/assets/icon.svg" alt="" />

                <h1 class="login-title">PlaatNotes</h1>
                <p class="login-tagline">{t('login.tagline')}</p>
            </div>

            <div class="login-card">{children}</div>

            <p class="login-footer">
                {t('login.made_by')}{' '}
                <a href="https://bplaat.nl" target="_blank" rel="noopener noreferrer">
                    Bastiaan van der Plaat
                </a>
            </p>
        </div>
    );
}
