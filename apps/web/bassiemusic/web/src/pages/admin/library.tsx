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
// The lookups of the catalog take long, so they are followed less often
const METADATA_POLL_INTERVAL = 5000;

type ForgetKind = 'missing' | 'catalog';

export function AdminLibraryPage() {
    usePageTitle(t('nav.library'));
    const { data, error, reload } = useFetch<LibraryResponse>('/api/library');
    const [forgetting, setForgetting] = useState<ForgetKind | null>(null);

    // Follow the progress of the scan and the lookups
    useEffect(() => {
        if (!data?.scanning && !data?.syncingMetadata) return;
        const timeout = setTimeout(reload, data.scanning ? POLL_INTERVAL : METADATA_POLL_INTERVAL);
        return () => clearTimeout(timeout);
    }, [data]);

    async function send(url: string, method: string, body?: unknown) {
        const res = await request(url, { method, body });
        if (!res.ok) showToast(t('app.save_error'), { error: true });
        reload();
    }

    if (error !== undefined) return <LoadError error={error} onRetry={reload} />;
    if (!data) return <Loading />;

    const { scanning, scannedFiles, totalFiles, lastScanAt, missingCount, catalogCount, syncingMetadata, errors } =
        data;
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
                    <button class="button" type="button" onClick={() => setForgetting('missing')}>
                        <DeleteIcon />
                        <span>{t('missing.forget')}</span>
                    </button>
                </section>
            )}

            {(catalogCount > 0 || syncingMetadata) && (
                <section class="box">
                    <h2 class="title is-5">{t('catalog.title')}</h2>
                    {syncingMetadata && (
                        <p class="block" role="status">
                            {t('catalog.syncing')}
                        </p>
                    )}
                    {catalogCount > 0 && (
                        <>
                            <p class="block">{tn('catalog.text', catalogCount)}</p>
                            <button class="button" type="button" onClick={() => setForgetting('catalog')}>
                                <DeleteIcon />
                                <span>{t('catalog.forget')}</span>
                            </button>
                        </>
                    )}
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
                    title={t(`${forgetting}.forget`)}
                    message={t(`${forgetting}.confirm`)}
                    confirmLabel={t(`${forgetting}.forget`)}
                    onConfirm={() => send(`/api/library/${forgetting}`, 'DELETE')}
                    onClose={() => setForgetting(null)}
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
