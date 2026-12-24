/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { useState } from 'preact/hooks';
import { type Session, type User } from '../../src-gen/api.ts';
import { useFetch } from '../hooks/use-fetch.ts';
import { useInfiniteList } from '../hooks/use-infinite-list.ts';
import { request } from '../services/api.service.ts';
import { formatDateTime, t } from '../services/i18n.service.ts';
import { $currentSessionId } from '../services/session.service.ts';
import { showToast } from '../services/toast.service.ts';
import { ListState } from './card-list.tsx';
import { ConfirmDialog } from './dialog.tsx';
import { LaptopIcon } from './icons.tsx';

function clientLabel({ client: { name, version, os } }: Session): string {
    const browser = [name, version].filter(Boolean).join(' ');
    return browser && os ? t('sessions.client', browser, os) : browser || (os ?? t('sessions.unknown'));
}

function locationLabel({ ip: { address, city, country } }: Session): string {
    const place = [city, country].filter(Boolean).join(', ');
    return address && place ? `${address} (${place})` : (address ?? place);
}

// The sessions of the user, or of all users with their names
export function SessionList({ url, showUsers }: { url: string; showUsers?: boolean }) {
    const list = useInfiniteList<Session>(url);
    const [revoking, setRevoking] = useState<Session | null>(null);

    async function revoke({ id }: Session) {
        const res = await request(`/api/sessions/${id}`, { method: 'DELETE' });
        if (res.ok) list.setItems((sessions) => sessions.filter((session) => session.id !== id));
        else showToast(t('app.save_error'), { error: true });
    }

    return (
        <>
            {list.items.map((session) => {
                const expired = Date.parse(session.expiresAt) < Date.now();
                return (
                    <article key={session.id} class="box session">
                        <LaptopIcon />
                        <div>
                            <h2 class="title is-6">
                                {clientLabel(session)}
                                {session.id === $currentSessionId.value && (
                                    <span class="tag is-link">{t('sessions.current')}</span>
                                )}
                                {expired && <span class="tag">{t('sessions.expired')}</span>}
                            </h2>
                            {showUsers && <SessionUser id={session.userId} />}
                            <p>{locationLabel(session)}</p>
                            <p class="has-text-weak">
                                {t('sessions.created', formatDateTime(session.createdAt))} {'\u00b7'}{' '}
                                {t('sessions.expires', formatDateTime(session.expiresAt))}
                            </p>
                        </div>
                        {session.id !== $currentSessionId.value && (
                            <button class="button" type="button" onClick={() => setRevoking(session)}>
                                {t('sessions.revoke')}
                            </button>
                        )}
                    </article>
                );
            })}
            <ListState list={list} icon={LaptopIcon} empty={t('sessions.empty')} />
            {revoking && (
                <ConfirmDialog
                    title={t('sessions.revoke')}
                    message={t('sessions.revoke_confirm', clientLabel(revoking))}
                    confirmLabel={t('sessions.revoke')}
                    onConfirm={() => revoke(revoking)}
                    onClose={() => setRevoking(null)}
                />
            )}
        </>
    );
}

function SessionUser({ id }: { id: string }) {
    const { data: user } = useFetch<User>(`/api/users/${id}`);
    return <p>{user ? `${user.firstName} ${user.lastName} (${user.email})` : '\u00a0'}</p>;
}
