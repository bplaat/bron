/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { SessionList } from '../../components/session-list.tsx';
import { SettingsLayout } from '../../components/settings-layout.tsx';
import { $authUser } from '../../services/session.service.ts';

export function SettingsSessionsPage() {
    return (
        <SettingsLayout>
            <SessionList url={`/api/users/${$authUser.value!.id}/sessions?limit=50`} />
        </SettingsLayout>
    );
}
