/*
 * Copyright (c) 2026-2027 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { useSignal } from '@preact/signals';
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
    useInfiniteScroll,
    useTitle,
} from 'plaatui';
import { $currentSessionId } from '../auth.ts';
import { accountConfig } from '../config.ts';
import { type Session } from '../types.ts';
import { listSessions, revokeSession } from '../users.ts';
import './sessions.css';

function clientLabel(session: Session): string {
    const { name, version, os } = session.client;
    if (name && version && os) return `${name} ${version} on ${os}`;
    if (name && version) return `${name} ${version}`;
    if (name && os) return `${name} on ${os}`;
    return name || '—';
}

function locationLabel(session: Session): string {
    const { address, city, country } = session.ip;
    const place = [city, country].filter(Boolean).join(', ');
    if (address && place) return `${address} (${place})`;
    return address || place || '—';
}

export function SessionsPage() {
    const { t, formatDate } = accountConfig().i18n;
    const { items: sessions, loading, hasMore, sentinelRef, setItems: setSessions } = useInfiniteScroll(listSessions);
    const confirmRevokeId = useSignal<string | null>(null);
    const currentSessionId = $currentSessionId.value;
    useTitle(t('page.sessions'));

    async function doRevoke() {
        const id = confirmRevokeId.value;
        if (!id) return;
        if (await revokeSession(id)) setSessions((sessions) => sessions.filter((session) => session.id !== id));
        confirmRevokeId.value = null;
    }

    return (
        <Page size="narrow">
            <PageTitle>{t('settings.sessions.heading')}</PageTitle>

            {sessions.length === 0 && (
                <LoadingText initial>
                    {t(loading ? 'settings.sessions.loading' : 'settings.sessions.empty')}
                </LoadingText>
            )}

            {sessions.length > 0 && (
                <div class="list">
                    {sessions.map((session) => {
                        const isCurrent = session.id === currentSessionId;
                        return (
                            <Card key={session.id} class="session" padded={false}>
                                <div class="session-icon">
                                    <LaptopIcon class="is-lg" />
                                </div>

                                <div class="session-body">
                                    <div class="session-head">
                                        <p class="session-name">{clientLabel(session)}</p>
                                        {isCurrent && <Badge accent>{t('settings.sessions.current')}</Badge>}
                                    </div>
                                    <p class="session-location">{locationLabel(session)}</p>
                                    <p class="session-meta">
                                        {t('settings.sessions.created', formatDate(session.createdAt))}
                                        {' · '}
                                        {t('settings.sessions.expires', formatDate(session.expiresAt))}
                                    </p>
                                </div>

                                {!isCurrent && (
                                    <SecondaryButton onClick={() => (confirmRevokeId.value = session.id)}>
                                        <HistoryIcon class="is-xs" />
                                        {t('settings.sessions.revoke')}
                                    </SecondaryButton>
                                )}
                            </Card>
                        );
                    })}
                </div>
            )}

            {hasMore && <div ref={sentinelRef} class="sentinel" />}
            {loading && sessions.length > 0 && <LoadingText>{t('settings.sessions.loading')}</LoadingText>}

            {confirmRevokeId.value && (
                <ConfirmDialog
                    title={t('settings.sessions.revoke')}
                    message={t('settings.sessions.confirm_revoke')}
                    confirmLabel={t('settings.sessions.revoke')}
                    cancelLabel={t('dialog.cancel')}
                    closeLabel={t('dialog.close')}
                    onConfirm={doRevoke}
                    onClose={() => (confirmRevokeId.value = null)}
                />
            )}
        </Page>
    );
}
