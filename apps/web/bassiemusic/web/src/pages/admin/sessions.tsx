/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { PageHeader } from '../../components/page-header.tsx';
import { SessionList } from '../../components/session-list.tsx';
import { usePageTitle } from '../../navigation.ts';
import { t } from '../../services/i18n.service.ts';

export function AdminSessionsPage() {
    usePageTitle(t('nav.sessions'));
    return (
        <>
            <PageHeader title={t('nav.sessions')} />
            <SessionList url="/api/sessions?limit=50" showUsers />
        </>
    );
}
