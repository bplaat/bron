/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { useEffect, useState } from 'preact/hooks';
import { type Report, type SpotifyImportResponse, type SpotifyImportStatus } from '../../../src-gen/api.ts';
import { AppearanceSettings } from '../../components/appearance-settings.tsx';
import { SubmitButton, TextField } from '../../components/form.tsx';
import { SettingsLayout } from '../../components/settings-layout.tsx';
import { useFetch } from '../../hooks/use-fetch.ts';
import { request, sendJson } from '../../services/api.service.ts';
import { $authConfig } from '../../services/auth.service.ts';
import { errorText, formatNumber, t, tn } from '../../services/i18n.service.ts';
import { $authUser, isDesktop } from '../../services/session.service.ts';
import { showToast } from '../../services/toast.service.ts';
import { updateUser } from '../../services/users.service.ts';

export function SettingsAccountPage() {
    return (
        <SettingsLayout>
            <ProfileForm />
            <AppearanceSettings />
            {$authConfig.value.passwordEnabled && <PasswordForm />}
            {!isDesktop() && <SpotifyImport />}
        </SettingsLayout>
    );
}

// A report without errors of the fields means that the server could not save
export function showSaveResult(report: Report | null, saved: string) {
    if (!report) showToast(saved);
    else if (Object.keys(report).length === 0) showToast(t('app.save_error'), { error: true });
}

function ProfileForm() {
    const user = $authUser.value!;
    const [firstName, setFirstName] = useState(user.firstName);
    const [lastName, setLastName] = useState(user.lastName);
    const [email, setEmail] = useState(user.email);
    const [currentPassword, setCurrentPassword] = useState('');
    const [report, setReport] = useState<Report | null>(null);
    const [loading, setLoading] = useState(false);

    // Whoever has the email can reset the password, so changing it needs the password
    const needsPassword = user.role !== 'admin' && email !== user.email;
    // The first OIDC login links by email, so then only admins change emails
    const canChangeEmail = !$authConfig.value.oidcName || user.role === 'admin';

    async function handleSubmit(event: Event) {
        event.preventDefault();
        setLoading(true);
        const { report } = await updateUser(user, {
            firstName,
            lastName,
            email,
            currentPassword: needsPassword ? currentPassword : undefined,
        });
        setLoading(false);
        setReport(report);
        if (!report) setCurrentPassword('');
        showSaveResult(report, t('settings.saved'));
    }

    return (
        <form class="box" onSubmit={handleSubmit}>
            <h2 class="title is-5">{t('settings.profile')}</h2>
            <div class="field-row">
                <TextField
                    id="first-name"
                    label={t('user.first_name')}
                    error={errorText(report, 'first_name')}
                    autocomplete="given-name"
                    required
                    value={firstName}
                    onValue={setFirstName}
                />
                <TextField
                    id="last-name"
                    label={t('user.last_name')}
                    error={errorText(report, 'last_name')}
                    autocomplete="family-name"
                    required
                    value={lastName}
                    onValue={setLastName}
                />
            </div>
            <TextField
                id="email"
                label={t('user.email')}
                error={errorText(report, 'email')}
                help={canChangeEmail ? undefined : t('error.email_admin_only')}
                type="email"
                autocomplete="email"
                required
                disabled={!canChangeEmail}
                value={email}
                onValue={setEmail}
            />
            {needsPassword && (
                <TextField
                    id="email-password"
                    label={t('settings.email_password')}
                    error={errorText(report, 'current_password')}
                    type="password"
                    autocomplete="current-password"
                    required
                    value={currentPassword}
                    onValue={setCurrentPassword}
                />
            )}
            <SubmitButton loading={loading}>{t('settings.save')}</SubmitButton>
        </form>
    );
}

function PasswordForm() {
    const [oldPassword, setOldPassword] = useState('');
    const [newPassword, setNewPassword] = useState('');
    const [confirmPassword, setConfirmPassword] = useState('');
    const [report, setReport] = useState<Report | null>(null);
    const [loading, setLoading] = useState(false);

    async function handleSubmit(event: Event) {
        event.preventDefault();
        if (newPassword !== confirmPassword) {
            setReport({ confirm_password: ['password_mismatch'] });
            return;
        }
        setLoading(true);
        const { report } = await sendJson(`/api/users/${$authUser.value!.id}/change-password`, 'POST', {
            oldPassword,
            newPassword,
        });
        setLoading(false);
        setReport(report);
        if (!report) {
            setOldPassword('');
            setNewPassword('');
            setConfirmPassword('');
        }
        showSaveResult(report, t('settings.password_changed'));
    }

    return (
        <form class="box" onSubmit={handleSubmit}>
            <h2 class="title is-5">{t('settings.change_password')}</h2>
            <TextField
                id="old-password"
                label={t('settings.current_password')}
                error={errorText(report, 'old_password')}
                type="password"
                autocomplete="current-password"
                required
                value={oldPassword}
                onValue={setOldPassword}
            />
            <TextField
                id="new-password"
                label={t('settings.new_password')}
                error={errorText(report, 'new_password')}
                type="password"
                autocomplete="new-password"
                required
                value={newPassword}
                onValue={setNewPassword}
            />
            <TextField
                id="confirm-password"
                label={t('settings.confirm_password')}
                error={errorText(report, 'confirm_password')}
                type="password"
                autocomplete="new-password"
                required
                value={confirmPassword}
                onValue={setConfirmPassword}
            />
            <SubmitButton loading={loading}>{t('settings.change_password')}</SubmitButton>
        </form>
    );
}

// The files of the export of Spotify that the server imports, the others are skipped
const SPOTIFY_FILES = /^(Playlist\d+|YourLibrary|StreamingHistory_music_\d+|Streaming_History_Audio_.+)\.json$/;
// The lookups in the catalogs take long, so they are followed slowly
const QUEUE_POLL_INTERVAL = 5000;

function SpotifyImport() {
    const statusUrl = `/api/users/${$authUser.value!.id}/spotify-import`;
    const { data: status, reload } = useFetch<SpotifyImportStatus>(statusUrl);
    const [loading, setLoading] = useState(false);
    const [result, setResult] = useState<SpotifyImportResponse | null>(null);

    // Follow the lookups of the queued items
    useEffect(() => {
        if (!status?.queued) return;
        const timeout = setTimeout(reload, QUEUE_POLL_INTERVAL);
        return () => clearTimeout(timeout);
    }, [status]);

    async function handleFiles(input: HTMLInputElement) {
        const files = [...(input.files ?? [])].filter((file) => SPOTIFY_FILES.test(file.name));
        input.value = '';
        if (files.length === 0) {
            showToast(t('spotify_import.no_files'), { error: true });
            return;
        }
        setLoading(true);
        setResult(null);
        const total: SpotifyImportResponse = { playlists: 0, likes: 0, plays: 0, queued: 0 };
        let failed = false;
        // One by one, as a history file can be large
        for (const file of files) {
            let body: unknown;
            try {
                body = JSON.parse(await file.text());
            } catch {
                failed = true;
                continue;
            }
            const res = await request(statusUrl, { method: 'POST', body });
            if (!res.ok) {
                failed = true;
                continue;
            }
            const counts: SpotifyImportResponse = await res.json();
            for (const key of Object.keys(total) as (keyof SpotifyImportResponse)[]) total[key] += counts[key];
        }
        setLoading(false);
        setResult(total);
        reload();
        if (failed) showToast(t('spotify_import.error'), { error: true });
    }

    return (
        <div class="box">
            <h2 class="title is-5">{t('spotify_import.title')}</h2>
            <p class="block">{t('spotify_import.text')}</p>
            {result && (
                <p class="block">
                    {t(
                        'spotify_import.result',
                        formatNumber(result.playlists),
                        formatNumber(result.likes),
                        formatNumber(result.plays),
                    )}
                </p>
            )}
            {!!status?.queued && <p class="block">{tn('spotify_import.queued', status.queued)}</p>}
            <label class={`button${loading ? ' is-loading' : ''}`}>
                {t('spotify_import.button')}
                <input
                    type="file"
                    accept=".json,application/json"
                    multiple
                    hidden
                    disabled={loading}
                    onChange={(event) => handleFiles(event.currentTarget)}
                />
            </label>
        </div>
    );
}
