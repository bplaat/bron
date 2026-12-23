/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import {
    Button,
    EmailOutlineIcon,
    Form,
    FormActions,
    FormField,
    FormInput,
    IconText,
    LockIcon,
    LoginIcon,
} from 'plaatui';
import { useEffect, useState } from 'preact/hooks';
import { useLocation } from 'wouter-preact';
import { type Report } from '../../../src-gen/api.ts';
import { AuthLayout } from '../../components/auth-layout.tsx';
import { resetPassword } from '../../services/auth.service.ts';
import { errorText, t } from '../../services/i18n.service.ts';

// Opened from a password reset mail, the token is in the fragment so it never reaches the server logs
export function AuthResetPassword() {
    const [, navigate] = useLocation();
    const [token] = useState(() => window.location.hash.slice(1));
    const [password, setPassword] = useState('');
    const [confirmPassword, setConfirmPassword] = useState('');
    const [report, setReport] = useState<Report | null>(token ? null : { token: [] });
    const [done, setDone] = useState(false);
    const [loading, setLoading] = useState(false);
    const mismatch = confirmPassword !== '' && password !== confirmPassword;

    useEffect(() => {
        document.title = `PlaatNotes - ${t('page.reset_password')}`;
        history.replaceState(null, '', window.location.pathname);
    }, []);

    async function handleSubmit(event: SubmitEvent) {
        event.preventDefault();
        if (password !== confirmPassword) return;
        setLoading(true);
        const result = await resetPassword(token, password);
        setLoading(false);
        setReport(result.report);
        setDone(result.ok);
    }

    if (done || report?.['token']) {
        return (
            <AuthLayout>
                {done ? (
                    <p class="login-message">{t('reset_password.done')}</p>
                ) : (
                    <div class="login-error" role="alert">
                        {t('reset_password.invalid_link')}
                    </div>
                )}
                <div class="login-actions">
                    <Button onClick={() => navigate(done ? '/' : '/auth/forgot-password', { replace: true })}>
                        <IconText>
                            {done ? <LoginIcon class="is-sm" /> : <EmailOutlineIcon class="is-sm" />}
                            {t(done ? 'reset_password.continue' : 'reset_password.new_link')}
                        </IconText>
                    </Button>
                </div>
            </AuthLayout>
        );
    }

    return (
        <AuthLayout>
            {report && !report['password'] && (
                <div class="login-error" role="alert">
                    {t('forgot_password.error')}
                </div>
            )}

            <Form onSubmit={handleSubmit}>
                <FormField id="password" label={t('settings.new_password')} error={errorText(report, 'password')}>
                    <FormInput
                        id="password"
                        type="password"
                        autocomplete="new-password"
                        required
                        minLength={8}
                        maxLength={128}
                        value={password}
                        onInput={(e) => setPassword((e.target as HTMLInputElement).value)}
                    />
                </FormField>
                <FormField
                    id="confirmPassword"
                    label={t('settings.confirm_password')}
                    error={mismatch ? t('error.password_mismatch') : undefined}
                >
                    <FormInput
                        id="confirmPassword"
                        type="password"
                        autocomplete="new-password"
                        required
                        value={confirmPassword}
                        onInput={(e) => setConfirmPassword((e.target as HTMLInputElement).value)}
                    />
                </FormField>

                <FormActions>
                    <Button type="submit" disabled={loading || mismatch}>
                        <IconText>
                            <LockIcon class="is-sm" />
                            {t('reset_password.submit')}
                        </IconText>
                    </Button>
                </FormActions>
            </Form>
        </AuthLayout>
    );
}
