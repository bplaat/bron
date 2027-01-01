/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { FolderOutlineIcon, ShieldKeyIcon, SidebarLayout } from 'plaatui';
import { RouteSidebarLink } from 'plaatui/router';
import { type ComponentChildren } from 'preact';
import { t } from '../services/i18n.service.ts';
import { Plaat2faNavbar } from './navbar.tsx';

export function AppLayout({ children, showSearch }: { children: ComponentChildren; showSearch?: boolean }) {
    return (
        <SidebarLayout
            navbar={<Plaat2faNavbar showSearch={showSearch} />}
            version={__APP_VERSION__}
            sidebar={
                <>
                    <RouteSidebarLink href="/" label={t('sidebar.accounts')} icon={ShieldKeyIcon} />
                    <RouteSidebarLink href="/groups" label={t('sidebar.groups')} icon={FolderOutlineIcon} />
                </>
            }
        >
            {children}
        </SidebarLayout>
    );
}
