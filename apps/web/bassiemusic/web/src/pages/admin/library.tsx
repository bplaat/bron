/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { type ComponentChildren } from 'preact';
import { useEffect, useState } from 'preact/hooks';
import { type LibraryResponse } from '../../../src-gen/api.ts';
import { ConfirmDialog } from '../../components/dialog.tsx';
import { DeleteIcon, RefreshIcon } from '../../components/icons.tsx';
import { PageHeader } from '../../components/page-header.tsx';
import { Loading, LoadError } from '../../components/states.tsx';
import { useFetch } from '../../hooks/use-fetch.ts';
import { usePageTitle } from '../../navigation.ts';
import { request } from '../../services/api.service.ts';
import { formatDateTime, formatLongDuration, formatNumber, t, tn } from '../../services/i18n.service.ts';
import { showToast } from '../../services/toast.service.ts';
import { formatBytes } from '../../utils.ts';

const POLL_INTERVAL = 1000;

export function AdminLibraryPage() {
    usePageTitle(t('nav.library'));
    const { data, error, reload } = useFetch<LibraryResponse>('/api/library');
    const [forgetting, setForgetting] = useState(false);

    // Follow the progress of the scan
    useEffect(() => {
        if (!data?.scanning) return;
        const timeout = setTimeout(reload, POLL_INTERVAL);
        return () => clearTimeout(timeout);
    }, [data]);

    async function send(url: string, method: string, body?: unknown) {
        const res = await request(url, { method, body });
        if (!res.ok) showToast(t('app.save_error'), { error: true });
        reload();
    }

    if (error !== undefined) return <LoadError error={error} onRetry={reload} />;
    if (!data) return <Loading />;

    const { scanning, scannedFiles, totalFiles, lastScanAt, missingCount, errors } = data;
    return (
        <>
            <PageHeader title={t('nav.library')} />
            <dl class="stats">
                <Stat label={t('nav.artists')}>{formatNumber(data.artistCount)}</Stat>
                <Stat label={t('nav.albums')}>{formatNumber(data.albumCount)}</Stat>
                <Stat label={t('nav.tracks')}>{formatNumber(data.trackCount)}</Stat>
                <Stat label={t('details.size')}>{formatBytes(data.size)}</Stat>
                <Stat label={t('track.duration')}>{formatLongDuration(data.durationMs)}</Stat>
            </dl>

            <section class="box">
                <h2 class="title is-5">{t('scan.title')}</h2>
                <p class="block">{t('scan.help')}</p>
                <div class="block scan-state" role="status">
                    {scanning ? (
                        <>
                            <p>{t('scan.progress', formatNumber(scannedFiles), formatNumber(totalFiles))}</p>
                            <progress
                                class="progress is-link is-small"
                                aria-label={t('scan.title')}
                                value={totalFiles > 0 ? scannedFiles : undefined}
                                max={totalFiles || 1}
                            />
                        </>
                    ) : (
                        <p>{lastScanAt ? t('scan.last', formatDateTime(lastScanAt)) : t('scan.never')}</p>
                    )}
                </div>
                <div class="buttons">
                    {([false, true] as const).map((full) => (
                        <button
                            key={`${full}`}
                            class="button"
                            type="button"
                            disabled={scanning}
                            onClick={() => void send('/api/library/scan', 'POST', { full })}
                        >
                            <RefreshIcon />
                            <span>{t(full ? 'scan.full' : 'scan.start')}</span>
                        </button>
                    ))}
                </div>
            </section>

            {missingCount > 0 && (
                <section class="box">
                    <h2 class="title is-5">{t('missing.title')}</h2>
                    <p class="block">{tn('missing.text', missingCount)}</p>
                    <button class="button" type="button" onClick={() => setForgetting(true)}>
                        <DeleteIcon />
                        <span>{t('missing.forget')}</span>
                    </button>
                </section>
            )}

            {errors.length > 0 && (
                <section class="box">
                    <h2 class="title is-5">{t('scan.errors')}</h2>
                    <ul class="scan-errors">
                        {errors.map(({ path, message }) => (
                            <li key={path}>
                                <strong>{path}</strong>
                                <span>{message}</span>
                            </li>
                        ))}
                    </ul>
                </section>
            )}

            {forgetting && (
                <ConfirmDialog
                    title={t('missing.forget')}
                    message={t('missing.confirm')}
                    confirmLabel={t('missing.forget')}
                    onConfirm={() => send('/api/library/missing', 'DELETE')}
                    onClose={() => setForgetting(false)}
                />
            )}
        </>
    );
}

function Stat({ label, children }: { label: string; children: ComponentChildren }) {
    return (
        <div class="box">
            <dt>{label}</dt>
            <dd class="title is-4">{children}</dd>
        </div>
    );
}
