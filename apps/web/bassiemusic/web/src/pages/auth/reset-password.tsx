/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { useEffect, useState } from 'preact/hooks';
import { type Report } from '../../../src-gen/api.ts';
import { AuthLayout } from '../../components/auth-layout.tsx';
import { SubmitButton, TextField } from '../../components/form.tsx';
import { navigate } from '../../navigation.ts';
import { resetPassword } from '../../services/auth.service.ts';
import { errorText, t } from '../../services/i18n.service.ts';

// Opened from a mail, the token is in the fragment so it never gets in the logs of the server
export function ResetPasswordPage() {
    const [token] = useState(() => window.location.hash.slice(1));
    const [password, setPassword] = useState('');
    const [confirmPassword, setConfirmPassword] = useState('');
    const [report, setReport] = useState<Report | null>(token ? null : { token: ['link_invalid'] });
    const [done, setDone] = useState(false);
    const [loading, setLoading] = useState(false);
    const mismatch = confirmPassword !== '' && password !== confirmPassword;

    useEffect(() => history.replaceState(null, '', window.location.pathname), []);

    async function handleSubmit(event: Event) {
        event.preventDefault();
        if (password !== confirmPassword) return;
        setLoading(true);
        const report = await resetPassword(token, password);
        setLoading(false);
        setReport(report);
        setDone(!report);
    }

    if (done || report?.['token']) {
        return (
            <AuthLayout
                title={t('reset.title')}
                message={{ text: t(done ? 'reset.done' : 'error.link_invalid'), error: !done }}
            >
                <button
                    class="button is-link"
                    type="button"
                    onClick={() => navigate(done ? '/' : '/auth/forgot-password', { replace: true })}
                >
                    {t(done ? 'login.back' : 'reset.new_link')}
                </button>
            </AuthLayout>
        );
    }

    return (
        <AuthLayout
            title={t('reset.title')}
            message={report && !report['password'] ? { text: t('login.failed'), error: true } : null}
        >
            <form onSubmit={handleSubmit}>
                <TextField
                    id="password"
                    label={t('settings.new_password')}
                    error={errorText(report, 'password')}
                    type="password"
                    autocomplete="new-password"
                    autofocus
                    required
                    value={password}
                    onValue={setPassword}
                />
                <TextField
                    id="confirm-password"
                    label={t('settings.confirm_password')}
                    error={mismatch ? t('error.password_mismatch') : undefined}
                    type="password"
                    autocomplete="new-password"
                    required
                    value={confirmPassword}
                    onValue={setConfirmPassword}
                />
                <SubmitButton loading={loading} disabled={loading || mismatch}>
                    {t('reset.submit')}
                </SubmitButton>
            </form>
        </AuthLayout>
    );
}
