/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import {
    Badge,
    Card,
    ConfirmDialog,
    HistoryIcon,
    LaptopIcon,
    LoadingText,
    Page,
    PageTitle,
    SecondaryButton,
    useLoad,
    useTitle,
} from 'plaatui';
import { useState } from 'preact/hooks';
import { type Session } from '../../../src-gen/api.ts';
import { SettingsLayout } from '../../components/settings-layout.tsx';
import { listSessions, revokeSession } from '../../services/account.service.ts';
import { $currentSessionId } from '../../services/auth.service.ts';
import { formatDate, t } from '../../services/i18n.service.ts';
import '../../components/item-card.css';

function clientLabel({ clientName, clientVersion, clientOs }: Session): string {
    const client = [clientName, clientVersion].filter(Boolean).join(' ');
    if (client && clientOs) return t('settings.sessions.client_on', client, clientOs);
    return client || clientOs || '—';
}

export function SettingsSessions() {
    const sessions = useLoad<Session[] | null>(listSessions, null);
    const [confirmRevokeId, setConfirmRevokeId] = useState<string | null>(null);
    const currentSessionId = $currentSessionId.value;

    useTitle(t('page.sessions'));

    async function doRevoke() {
        if (!confirmRevokeId) return;
        if (await revokeSession(confirmRevokeId)) {
            sessions.value = sessions.value?.filter((s) => s.id !== confirmRevokeId) ?? null;
        }
        setConfirmRevokeId(null);
    }

    return (
        <SettingsLayout>
            <Page size="narrow">
                <PageTitle>{t('settings.sessions.heading')}</PageTitle>
                {sessions.value === null && <LoadingText initial>{t('app.loading')}</LoadingText>}
                {sessions.value && (
                    <div class="list">
                        {sessions.value.map((session) => {
                            const isCurrent = session.id === currentSessionId;
                            return (
                                <Card key={session.id} class="item-card" padded={false}>
                                    <div class="item-card-icon">
                                        <LaptopIcon class="is-lg" />
                                    </div>
                                    <div class="item-card-body">
                                        <div class="item-card-head">
                                            <p class="item-card-name">{clientLabel(session)}</p>
                                            {isCurrent && <Badge accent>{t('settings.sessions.current')}</Badge>}
                                            {session.mfa && <Badge>{t('settings.sessions.mfa')}</Badge>}
                                        </div>
                                        <p class="item-card-detail">{session.ipAddress}</p>
                                        <p class="item-card-meta">
                                            {t('settings.sessions.created', formatDate(session.createdAt))}
                                            {' · '}
                                            {t('settings.sessions.expires', formatDate(session.expiresAt))}
                                        </p>
                                    </div>
                                    {!isCurrent && (
                                        <SecondaryButton onClick={() => setConfirmRevokeId(session.id)}>
                                            <HistoryIcon class="is-xs" />
                                            {t('settings.sessions.revoke')}
                                        </SecondaryButton>
                                    )}
                                </Card>
                            );
                        })}
                    </div>
                )}
            </Page>

            {confirmRevokeId && (
                <ConfirmDialog
                    title={t('settings.sessions.revoke')}
                    message={t('settings.sessions.confirm_revoke')}
                    confirmLabel={t('settings.sessions.revoke')}
                    cancelLabel={t('dialog.cancel')}
                    closeLabel={t('dialog.close')}
                    onConfirm={doRevoke}
                    onClose={() => setConfirmRevokeId(null)}
                />
            )}
        </SettingsLayout>
    );
}
