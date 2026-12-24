/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { useState } from 'preact/hooks';
import { type Report } from '../../../src-gen/api.ts';
import { AppearanceSettings } from '../../components/appearance-settings.tsx';
import { SubmitButton, TextField } from '../../components/form.tsx';
import { SettingsLayout } from '../../components/settings-layout.tsx';
import { sendJson } from '../../services/api.service.ts';
import { $authConfig } from '../../services/auth.service.ts';
import { errorText, t } from '../../services/i18n.service.ts';
import { $authUser } from '../../services/session.service.ts';
import { showToast } from '../../services/toast.service.ts';
import { updateUser } from '../../services/users.service.ts';

export function SettingsAccountPage() {
    return (
        <SettingsLayout>
            <ProfileForm />
            <AppearanceSettings />
            {$authConfig.value.passwordEnabled && <PasswordForm />}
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
