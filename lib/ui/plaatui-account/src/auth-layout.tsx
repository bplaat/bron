/*
 * Copyright (c) 2026-2027 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { LoginLayout } from 'plaatui';
import { type ComponentChildren } from 'preact';
import { accountConfig } from './config.ts';

export function AuthLayout({ children }: { children: ComponentChildren }) {
    const { name, i18n } = accountConfig();
    return (
        <LoginLayout
            image="/assets/icon.svg"
            name={name}
            tagline={i18n.t('login.tagline')}
            footer={
                <>
                    {i18n.t('login.made_by')}{' '}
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
