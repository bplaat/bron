/*
 * Copyright (c) 2026-2027 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { useSignal } from '@preact/signals';
import {
    bindValue,
    Button,
    EmailOutlineIcon,
    Form,
    FormActions,
    FormField,
    FormInput,
    IconText,
    LockIcon,
    LoginIcon,
    type Report,
    useTitle,
} from 'plaatui';
import { useEffect, useState } from 'preact/hooks';
import { useLocation } from 'wouter-preact';
import { AuthLayout } from '../auth-layout.tsx';
import { resetPassword } from '../auth.ts';
import { accountConfig } from '../config.ts';

// Opened from a password reset mail, the token is in the fragment so it never reaches the server logs
export function ResetPasswordPage() {
    const { t, errorText } = accountConfig().i18n;
    const [, navigate] = useLocation();
    const [token] = useState(() => window.location.hash.slice(1));
    const password = useSignal('');
    const confirmPassword = useSignal('');
    const report = useSignal<Report | null>(token ? null : { token: [] });
    const done = useSignal(false);
    const loading = useSignal(false);
    const mismatch = confirmPassword.value !== '' && password.value !== confirmPassword.value;
    useTitle(t('page.reset_password'));

    useEffect(() => {
        history.replaceState(null, '', window.location.pathname);
    }, []);

    async function handleSubmit(event: SubmitEvent) {
        event.preventDefault();
        if (password.value !== confirmPassword.value) return;
        loading.value = true;
        const result = await resetPassword(token, password.value);
        loading.value = false;
        report.value = result.report;
        done.value = !result.report;
    }

    if (done.value || report.value?.['token']) {
        return (
            <AuthLayout>
                {done.value ? (
                    <p class="login-message">{t('reset_password.done')}</p>
                ) : (
                    <div class="login-error" role="alert">
                        {t('reset_password.invalid_link')}
                    </div>
                )}
                <div class="login-actions">
                    <Button onClick={() => navigate(done.value ? '/' : '/auth/forgot-password', { replace: true })}>
                        <IconText>
                            {done.value ? <LoginIcon class="is-sm" /> : <EmailOutlineIcon class="is-sm" />}
                            {t(done.value ? 'reset_password.continue' : 'reset_password.new_link')}
                        </IconText>
                    </Button>
                </div>
            </AuthLayout>
        );
    }

    return (
        <AuthLayout>
            {report.value && !report.value['password'] && (
                <div class="login-error" role="alert">
                    {t('forgot_password.error')}
                </div>
            )}

            <Form onSubmit={handleSubmit}>
                <FormField id="password" label={t('settings.new_password')} error={errorText(report.value, 'password')}>
                    <FormInput
                        id="password"
                        type="password"
                        autocomplete="new-password"
                        required
                        minLength={8}
                        maxLength={128}
                        {...bindValue(password)}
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
                        {...bindValue(confirmPassword)}
                    />
                </FormField>

                <FormActions>
                    <Button type="submit" disabled={loading.value || mismatch}>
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
