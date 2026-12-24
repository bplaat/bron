/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { useEffect, useState } from 'preact/hooks';
import { type DesktopResponse, type Report } from '../../../src-gen/api.ts';
import { AppearanceSettings } from '../../components/appearance-settings.tsx';
import { SubmitButton, TextField } from '../../components/form.tsx';
import { FolderIcon, LogoutIcon, SyncIcon } from '../../components/icons.tsx';
import { PageHeader } from '../../components/page-header.tsx';
import { Loading } from '../../components/states.tsx';
import { usePageTitle } from '../../navigation.ts';
import {
    $desktop,
    loadDesktop,
    loginToServer,
    logoutOfServer,
    pickFolder,
    setPinned,
    syncNow,
} from '../../services/desktop.service.ts';
import { errorText, formatDateTime, formatNumber, t, type TranslationKey } from '../../services/i18n.service.ts';
import { cx, formatBytes } from '../../utils.ts';

const POLL_INTERVAL = 1000;
const LOGIN_ERRORS: Record<number, TranslationKey> = {
    401: 'login.error',
    403: 'desktop.no_password_login',
    429: 'login.rate_limited',
    502: 'desktop.unreachable',
};

// The settings of the desktop app, which has no account of its own
export function SettingsDesktopPage() {
    usePageTitle(t('nav.settings'));
    const desktop = $desktop.value;

    useEffect(() => {
        void loadDesktop();
        const interval = setInterval(() => void loadDesktop(), POLL_INTERVAL);
        return () => clearInterval(interval);
    }, []);

    return (
        <div class="is-narrow">
            <PageHeader title={t('nav.settings')} />
            {desktop ? (
                <>
                    <FolderSettings folder={desktop.folder} />
                    {desktop.server?.loggedIn ? (
                        <ServerSettings desktop={desktop} server={desktop.server} />
                    ) : (
                        <ServerLogin
                            key={desktop.server?.url}
                            url={desktop.server?.url}
                            email={desktop.server?.email}
                        />
                    )}
                </>
            ) : (
                <Loading />
            )}
            <AppearanceSettings />
        </div>
    );
}

function FolderSettings({ folder }: { folder: string }) {
    return (
        <section class="box">
            <h2 class="title is-5">{t('desktop.folder')}</h2>
            <p class="block">{t('desktop.folder_help')}</p>
            <p class="block folder-path">{folder}</p>
            <button class="button" type="button" onClick={() => void pickFolder()}>
                <FolderIcon />
                <span>{t('desktop.folder_pick')}</span>
            </button>
        </section>
    );
}

function ServerLogin({ url: serverUrl, email: serverEmail }: { url?: string; email?: string }) {
    const [url, setUrl] = useState(serverUrl ?? '');
    const [email, setEmail] = useState(serverEmail ?? '');
    const [password, setPassword] = useState('');
    const [report, setReport] = useState<Report | null>(null);
    const [error, setError] = useState<string | null>(serverUrl ? t('desktop.session_ended') : null);
    const [loading, setLoading] = useState(false);

    async function handleSubmit(event: Event) {
        event.preventDefault();
        setLoading(true);
        const res = await loginToServer(url.trim(), email, password);
        setLoading(false);
        if (res.ok) return;
        setReport(res.status === 400 ? await res.json().catch(() => null) : null);
        if (res.status === 400) setError(null);
        else setError(t(LOGIN_ERRORS[res.status] ?? 'app.save_error'));
    }

    return (
        <form class="box" onSubmit={handleSubmit}>
            <h2 class="title is-5">{t('desktop.server')}</h2>
            <p class="block">{t('desktop.server_help')}</p>
            {error && (
                <div class="notification is-danger" role="alert">
                    {error}
                </div>
            )}
            <TextField
                id="server-url"
                label={t('desktop.server_url')}
                error={errorText(report, 'url')}
                type="url"
                placeholder="https://music.example.com"
                required
                value={url}
                onValue={setUrl}
            />
            <TextField
                id="server-email"
                label={t('user.email')}
                error={errorText(report, 'email')}
                type="email"
                autocomplete="username"
                required
                value={email}
                onValue={setEmail}
            />
            <TextField
                id="server-password"
                label={t('login.password')}
                error={errorText(report, 'password')}
                type="password"
                autocomplete="current-password"
                required
                value={password}
                onValue={setPassword}
            />
            <SubmitButton loading={loading}>{t('login.submit')}</SubmitButton>
        </form>
    );
}

interface ServerSettingsProps {
    desktop: DesktopResponse;
    server: NonNullable<DesktopResponse['server']>;
}

function ServerSettings({ desktop, server }: ServerSettingsProps) {
    const { syncing, downloadedFiles, totalDownloads, downloadedBytes, totalBytes, lastSyncAt, libraryPinned } =
        desktop;
    return (
        <section class="box">
            <h2 class="title is-5">
                {t('desktop.server')}
                <span class={cx('tag', server.online && 'is-link')}>
                    {t(server.online ? 'desktop.online' : 'desktop.offline')}
                </span>
            </h2>
            <p class="block">{t('desktop.logged_in', server.email, server.url)}</p>

            <div class="block">
                {totalDownloads > 0 && downloadedFiles < totalDownloads ? (
                    <>
                        <p>
                            {t('desktop.downloading', formatNumber(downloadedFiles), formatNumber(totalDownloads))}{' '}
                            <span class="has-text-weak">
                                {t('details.of', formatBytes(downloadedBytes), formatBytes(totalBytes))}
                            </span>
                        </p>
                        <progress class="progress is-link is-small" value={downloadedBytes} max={totalBytes || 1} />
                    </>
                ) : (
                    <p>
                        {syncing
                            ? t('desktop.syncing')
                            : lastSyncAt
                              ? t('desktop.last_sync', formatDateTime(lastSyncAt))
                              : t('desktop.never_synced')}
                    </p>
                )}
                {desktop.error && <p class="has-text-danger">{desktop.error}</p>}
            </div>

            <label class="checkbox block">
                <input
                    type="checkbox"
                    checked={libraryPinned}
                    onChange={(event) => void setPinned('library', undefined, event.currentTarget.checked)}
                />{' '}
                {t('desktop.keep_everything')}
            </label>

            <div class="buttons">
                <button
                    class={cx('button', syncing && 'is-loading')}
                    type="button"
                    disabled={syncing}
                    onClick={() => void syncNow()}
                >
                    <SyncIcon />
                    <span>{t('desktop.sync_now')}</span>
                </button>
                <button class="button" type="button" onClick={() => void logoutOfServer()}>
                    <LogoutIcon />
                    <span>{t('nav.logout')}</span>
                </button>
            </div>
        </section>
    );
}
