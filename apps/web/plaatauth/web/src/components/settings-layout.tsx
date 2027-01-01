/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { AccountIcon, LaptopIcon, LockIcon, SidebarLayout } from 'plaatui';
import { RouteSidebarLink } from 'plaatui/router';
import { type ComponentChildren } from 'preact';
import { t } from '../services/i18n.service.ts';
import { PlaatAuthNavbar } from './navbar.tsx';

export function SettingsLayout({ children }: { children: ComponentChildren }) {
    return (
        <SidebarLayout
            navbar={<PlaatAuthNavbar />}
            version={__APP_VERSION__}
            sidebar={
                <>
                    <RouteSidebarLink href="/settings" label={t('sidebar.account')} icon={AccountIcon} />
                    <RouteSidebarLink href="/settings/security" label={t('sidebar.security')} icon={LockIcon} />
                    <RouteSidebarLink href="/settings/sessions" label={t('sidebar.sessions')} icon={LaptopIcon} />
                </>
            }
        >
            {children}
        </SidebarLayout>
    );
}
