/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import {
    Badge,
    Card,
    ConfirmDialog,
    EmptyState,
    LinkIcon,
    LoadingText,
    LogoutIcon,
    Page,
    PageTitle,
    SecondaryButton,
} from 'plaatui';
import { useEffect, useState } from 'preact/hooks';
import { type ConnectedApp } from '../../src-gen/api.ts';
import { AppIcon } from '../components/app-icon.tsx';
import { AppLayout } from '../components/app-layout.tsx';
import { listConnectedApps, revokeConnectedApp } from '../services/account.service.ts';
import { formatDate, t } from '../services/i18n.service.ts';
import '../components/item-card.css';

// What an app can read, in words
function accessLabel(app: ConnectedApp): string {
    if (app.kind === 'forward_auth') return t('connected_apps.access_forward_auth');
    const scopes = (app.scope ?? '').split(' ').filter((scope) => scope !== 'openid');
    if (scopes.length === 0) return t('connected_apps.access_sign_in');
    return t('connected_apps.access', scopes.map((scope) => t(`connected_apps.scope_${scope}`)).join(', '));
}

export function ConnectedApps() {
    const [apps, setApps] = useState<ConnectedApp[] | null>(null);
    const [confirm, setConfirm] = useState<ConnectedApp | null>(null);

    useEffect(() => {
        document.title = `PlaatAuth - ${t('page.connected_apps')}`;
        void listConnectedApps().then(setApps);
    }, []);

    async function doRevoke() {
        if (confirm && (await revokeConnectedApp(confirm.id))) {
            setApps((apps) => apps?.filter((app) => app.id !== confirm.id) ?? null);
        }
        setConfirm(null);
    }

    return (
        <AppLayout>
            <Page size="narrow">
                <PageTitle>{t('connected_apps.heading')}</PageTitle>
                {apps === null && <LoadingText initial>{t('app.loading')}</LoadingText>}
                {apps?.length === 0 && (
                    <EmptyState icon={<LinkIcon class="is-huge" />} message={t('connected_apps.empty')} />
                )}
                {apps && apps.length > 0 && (
                    <div class="list">
                        {apps.map((app) => (
                            <Card key={app.id} class="item-card" padded={false}>
                                <AppIcon app={app} size="small" />
                                <div class="item-card-body">
                                    <div class="item-card-head">
                                        <p class="item-card-name">{app.name}</p>
                                        <Badge>{t(`connected_apps.kind_${app.kind}`)}</Badge>
                                    </div>
                                    <p class="item-card-detail">{accessLabel(app)}</p>
                                    <p class="item-card-meta">
                                        {t('connected_apps.first_used', formatDate(app.firstUsedAt))}
                                        {' · '}
                                        {t('connected_apps.last_used', formatDate(app.lastUsedAt))}
                                    </p>
                                </div>
                                <SecondaryButton onClick={() => setConfirm(app)}>
                                    <LogoutIcon class="is-xs" />
                                    {t('connected_apps.revoke')}
                                </SecondaryButton>
                            </Card>
                        ))}
                    </div>
                )}
            </Page>

            {confirm && (
                <ConfirmDialog
                    title={t('connected_apps.revoke')}
                    message={t('connected_apps.confirm_revoke', confirm.name)}
                    confirmLabel={t('connected_apps.revoke')}
                    cancelLabel={t('dialog.cancel')}
                    closeLabel={t('dialog.close')}
                    onConfirm={doRevoke}
                    onClose={() => setConfirm(null)}
                />
            )}
        </AppLayout>
    );
}
