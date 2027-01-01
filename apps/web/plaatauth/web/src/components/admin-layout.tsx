/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { AccountMultipleIcon, AppsIcon, FolderOutlineIcon, HistoryIcon, SidebarLayout } from 'plaatui';
import { RouteSidebarLink } from 'plaatui/router';
import { type ComponentChildren } from 'preact';
import { t } from '../services/i18n.service.ts';
import { PlaatAuthNavbar } from './navbar.tsx';

export function AdminLayout({ children }: { children: ComponentChildren }) {
    return (
        <SidebarLayout
            navbar={<PlaatAuthNavbar />}
            version={__APP_VERSION__}
            sidebar={
                <>
                    <RouteSidebarLink href="/admin/users" label={t('sidebar.users')} icon={AccountMultipleIcon} />
                    <RouteSidebarLink href="/admin/groups" label={t('sidebar.groups')} icon={FolderOutlineIcon} />
                    <RouteSidebarLink href="/admin/apps" label={t('sidebar.admin_apps')} icon={AppsIcon} />
                    <RouteSidebarLink href="/admin/events" label={t('sidebar.events')} icon={HistoryIcon} />
                </>
            }
        >
            {children}
        </SidebarLayout>
    );
}
