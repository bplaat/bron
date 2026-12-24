/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { type ComponentChildren } from 'preact';
import { usePageTitle } from '../navigation.ts';
import { t } from '../services/i18n.service.ts';
import { PageHeader } from './page-header.tsx';
import { Tabs } from './tabs.tsx';

export function SettingsLayout({ children }: { children: ComponentChildren }) {
    usePageTitle(t('nav.settings'));
    return (
        <div class="is-narrow">
            <PageHeader title={t('nav.settings')} />
            <Tabs
                label={t('nav.settings')}
                tabs={{ '/settings': t('settings.account'), '/settings/sessions': t('nav.sessions') }}
            />
            {children}
        </div>
    );
}
