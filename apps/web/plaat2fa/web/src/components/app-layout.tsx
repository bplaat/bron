/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { FolderOutlineIcon, ShieldKeyIcon, SidebarLayout } from 'plaatui';
import { type ComponentChildren } from 'preact';
import { t } from '../services/i18n.service.ts';
import { Plaat2faNavbar } from './navbar.tsx';
import { SidebarLink } from './sidebar-link.tsx';

export function AppLayout({ children, showSearch }: { children: ComponentChildren; showSearch?: boolean }) {
    return (
        <SidebarLayout
            navbar={<Plaat2faNavbar showSearch={showSearch} />}
            version={__APP_VERSION__}
            sidebar={
                <>
                    <SidebarLink href="/" label={t('sidebar.accounts')} icon={ShieldKeyIcon} />
                    <SidebarLink href="/groups" label={t('sidebar.groups')} icon={FolderOutlineIcon} />
                </>
            }
        >
            {children}
        </SidebarLayout>
    );
}
