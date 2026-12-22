/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { Badge, Card, LoadingText, Page, PageTitle, Table } from 'plaatui';
import { useEffect } from 'preact/hooks';
import { type EventKind } from '../../../src-gen/api.ts';
import { AdminLayout } from '../../components/admin-layout.tsx';
import { useInfiniteScroll } from '../../hooks/use-infinite-scroll.ts';
import { listEvents } from '../../services/admin.service.ts';
import { formatDate, t } from '../../services/i18n.service.ts';

const WARNING_KINDS: EventKind[] = ['login_failed', 'mfa_failed', 'access_denied', 'token_reuse'];

export function AdminEvents() {
    const { items: events, loading, hasMore, sentinelRef } = useInfiniteScroll(listEvents);

    useEffect(() => {
        document.title = `PlaatAuth - ${t('admin.events.heading')}`;
    }, []);

    return (
        <AdminLayout>
            <Page size="wide">
                <PageTitle>{t('admin.events.heading')}</PageTitle>
                <Card clipped padded={false}>
                    {!loading && events.length === 0 && <LoadingText padded>{t('admin.events.empty')}</LoadingText>}
                    {events.length > 0 && (
                        <Table>
                            <thead>
                                <tr>
                                    <th>{t('admin.events.col_kind')}</th>
                                    <th>{t('admin.events.col_user')}</th>
                                    <th class="col-hide-sm">{t('admin.events.col_app')}</th>
                                    <th class="col-hide-md">{t('admin.events.col_ip')}</th>
                                    <th class="col-hide-lg">{t('admin.events.col_detail')}</th>
                                    <th>{t('admin.events.col_time')}</th>
                                </tr>
                            </thead>
                            <tbody>
                                {events.map((event) => (
                                    <tr key={event.id}>
                                        <td>
                                            <Badge accent={!WARNING_KINDS.includes(event.kind)}>
                                                {t(`admin.events.kind_${event.kind}`)}
                                            </Badge>
                                        </td>
                                        <td>{event.username ?? '—'}</td>
                                        <td class="col-hide-sm">{event.appName ?? '—'}</td>
                                        <td class="col-hide-md has-text-muted">{event.ipAddress}</td>
                                        <td class="col-hide-lg has-text-subtle">{event.detail ?? ''}</td>
                                        <td class="has-text-subtle">{formatDate(event.createdAt)}</td>
                                    </tr>
                                ))}
                            </tbody>
                        </Table>
                    )}
                    {hasMore && <div ref={sentinelRef} class="sentinel" />}
                    {loading && <LoadingText padded>{t('app.loading')}</LoadingText>}
                </Card>
            </Page>
        </AdminLayout>
    );
}
