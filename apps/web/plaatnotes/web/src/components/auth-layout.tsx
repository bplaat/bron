/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { LoginLayout } from 'plaatui';
import { type ComponentChildren } from 'preact';
import { t } from '../services/i18n.service.ts';

export function AuthLayout({ children }: { children: ComponentChildren }) {
    return (
        <LoginLayout
            image="/assets/icon.svg"
            name="PlaatNotes"
            tagline={t('login.tagline')}
            footer={
                <>
                    {t('login.made_by')}{' '}
                    <a href="https://bplaat.nl" target="_blank" rel="noopener noreferrer">
                        Bastiaan van der Plaat
                    </a>
                </>
            }
        >
            {children}
        </LoginLayout>
    );
}
