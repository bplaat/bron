/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { useEffect, useState } from 'preact/hooks';
import {
    type DesktopOidcLogin,
    type DesktopResponse,
    type DesktopServerConfig,
    type Report,
} from '../../../src-gen/api.ts';
import { AppearanceSettings } from '../../components/appearance-settings.tsx';
import { SubmitButton, TextField } from '../../components/form.tsx';
import { FolderIcon, LoginIcon, LogoutIcon, SyncIcon } from '../../components/icons.tsx';
import { PageHeader } from '../../components/page-header.tsx';
import { Loading } from '../../components/states.tsx';
import { usePageTitle } from '../../navigation.ts';
import {
    $desktop,
    getServerConfig,
    loadDesktop,
    loginToServer,
    logoutOfServer,
    removeSpotify,
    saveSpotify,
    pickFolder,
    setPinned,
    startOidcLogin,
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
                    <SpotifySettings clientId={desktop.spotifyClientId} />
                    {desktop.server?.loggedIn ? (
                        <ServerSettings desktop={desktop} server={desktop.server} />
                    ) : (
                        <ServerLogin
                            key={desktop.server?.url}
                            url={desktop.server?.url}
                            email={desktop.server?.email}
                            oidcLogin={desktop.oidcLogin}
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

// Photos of the artists of the music on this computer, the server finds those of its own artists
function SpotifySettings({ clientId: savedClientId }: { clientId?: string }) {
    const [clientId, setClientId] = useState('');
    const [clientSecret, setClientSecret] = useState('');
    const [report, setReport] = useState<Report | null>(null);
    const [loading, setLoading] = useState(false);

    async function handleSave(event: Event) {
        event.preventDefault();
        setLoading(true);
        const { report } = await saveSpotify(clientId, clientSecret);
        setLoading(false);
        setReport(report);
        if (!report) setClientSecret('');
    }

    return (
        <section class="box">
            <h2 class="title is-5">{t('desktop.spotify')}</h2>
            <p class="block">
                {t('desktop.spotify_help')}{' '}
                <a class="link" href="https://developer.spotify.com/dashboard" target="_blank" rel="noreferrer">
                    {t('desktop.spotify_dashboard')}
                </a>
            </p>
            {savedClientId ? (
                <>
                    <p class="block">{t('desktop.spotify_connected', savedClientId)}</p>
                    <button class="button" type="button" onClick={() => void removeSpotify()}>
                        {t('desktop.spotify_remove')}
                    </button>
                </>
            ) : (
                <form onSubmit={handleSave}>
                    <TextField
                        id="spotify-client-id"
                        label={t('desktop.spotify_client_id')}
                        error={errorText(report, 'client_id')}
                        autocomplete="off"
                        required
                        value={clientId}
                        onValue={setClientId}
                    />
                    <TextField
                        id="spotify-client-secret"
                        label={t('desktop.spotify_client_secret')}
                        error={errorText(report, 'client_secret')}
                        type="password"
                        autocomplete="off"
                        required
                        value={clientSecret}
                        onValue={setClientSecret}
                    />
                    <SubmitButton loading={loading}>{t('app.save')}</SubmitButton>
                </form>
            )}
        </section>
    );
}

interface ServerLoginProps {
    url?: string;
    email?: string;
    oidcLogin?: DesktopOidcLogin;
}

// Like the login of the web app: first the address, then the login methods of that server
function ServerLogin({ url: serverUrl, email: serverEmail, oidcLogin }: ServerLoginProps) {
    const [url, setUrl] = useState(serverUrl ?? '');
    const [config, setConfig] = useState<DesktopServerConfig | null>(null);
    const [email, setEmail] = useState(serverEmail ?? '');
    const [password, setPassword] = useState('');
    const [authorizeUrl, setAuthorizeUrl] = useState<string | null>(null);
    const [report, setReport] = useState<Report | null>(null);
    const [error, setError] = useState<string | null>(serverUrl ? t('desktop.session_ended') : null);
    const [loading, setLoading] = useState(false);

    async function showError(res: Response) {
        setReport(res.status === 400 ? await res.json().catch(() => null) : null);
        setError(res.status === 400 ? null : t(LOGIN_ERRORS[res.status] ?? 'app.save_error'));
    }

    async function handleContinue(event: Event) {
        event.preventDefault();
        setLoading(true);
        const res = await getServerConfig(url.trim());
        setLoading(false);
        if (!res.ok) return showError(res);
        setConfig(await res.json());
        setReport(null);
        setError(null);
    }

    async function handleLogin(event: Event) {
        event.preventDefault();
        setLoading(true);
        const res = await loginToServer(config!.url, email, password);
        setLoading(false);
        if (!res.ok) await showError(res);
    }

    async function handleOidcLogin() {
        setError(null);
        setAuthorizeUrl(await startOidcLogin(config!.url));
    }

    if (!config) {
        return (
            <form class="box" onSubmit={handleContinue}>
                <h2 class="title is-5">{t('desktop.server')}</h2>
                <p class="block">{t('desktop.server_help')}</p>
                <ErrorMessage error={error} />
                <TextField
                    id="server-url"
                    label={t('desktop.server_url')}
                    error={errorText(report, 'url')}
                    inputMode="url"
                    autocapitalize="off"
                    placeholder="music.example.com"
                    required
                    value={url}
                    onValue={setUrl}
                />
                <SubmitButton loading={loading}>{t('desktop.continue')}</SubmitButton>
            </form>
        );
    }

    const { passwordEnabled, passwordResetEnabled, oidcName } = config;
    return (
        <section class="box">
            <h2 class="title is-5">{t('desktop.server')}</h2>
            <p class="block">{t('desktop.log_in_to', config.url)}</p>
            <ErrorMessage error={error ?? (oidcLogin === 'failed' ? t('login.oidc_error') : null)} />
            {passwordEnabled && (
                <form onSubmit={handleLogin}>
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
                    <div class="auth-buttons">
                        <SubmitButton loading={loading}>{t('login.submit')}</SubmitButton>
                        {passwordResetEnabled && (
                            <a
                                class="link"
                                href={`${config.url}/auth/forgot-password`}
                                target="_blank"
                                rel="noreferrer"
                            >
                                {t('login.forgot')}
                            </a>
                        )}
                    </div>
                </form>
            )}
            {oidcName &&
                (oidcLogin === 'waiting' ? (
                    <p class="block oidc-button">
                        {t('desktop.oidc_waiting')}{' '}
                        {authorizeUrl && (
                            <a class="link" href={authorizeUrl} target="_blank" rel="noreferrer">
                                {t('desktop.oidc_open')}
                            </a>
                        )}
                    </p>
                ) : (
                    <button
                        class={cx('button is-fullwidth oidc-button', !passwordEnabled && 'is-link')}
                        type="button"
                        onClick={() => void handleOidcLogin()}
                    >
                        <LoginIcon />
                        <span>{t('login.oidc', oidcName)}</span>
                    </button>
                ))}
            <p class="block oidc-button">
                <button class="link" type="button" onClick={() => setConfig(null)}>
                    {t('desktop.change_server')}
                </button>
            </p>
        </section>
    );
}

function ErrorMessage({ error }: { error: string | null }) {
    if (!error) return null;
    return (
        <div class="notification is-danger" role="alert">
            {error}
        </div>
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
