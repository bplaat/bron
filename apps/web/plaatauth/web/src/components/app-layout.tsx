/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { AppsIcon, LinkIcon, SidebarLayout } from 'plaatui';
import { type ComponentChildren } from 'preact';
import { t } from '../services/i18n.service.ts';
import { PlaatAuthNavbar } from './navbar.tsx';
import { SidebarLink } from './sidebar-link.tsx';

export function AppLayout({ children }: { children: ComponentChildren }) {
    return (
        <SidebarLayout
            navbar={<PlaatAuthNavbar />}
            version={__APP_VERSION__}
            sidebar={
                <>
                    <SidebarLink href="/" label={t('sidebar.apps')} icon={AppsIcon} />
                    <SidebarLink href="/connected-apps" label={t('sidebar.connected_apps')} icon={LinkIcon} />
                </>
            }
        >
            {children}
        </SidebarLayout>
    );
}
