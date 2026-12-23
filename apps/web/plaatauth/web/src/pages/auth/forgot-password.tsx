/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { Button, EmailOutlineIcon, Form, FormActions, FormField, FormInput, IconText, LoginIcon } from 'plaatui';
import { useEffect, useState } from 'preact/hooks';
import { Link, useLocation } from 'wouter-preact';
import { AuthLayout } from '../../components/auth-layout.tsx';
import { forgotPassword, type ForgotPasswordResult } from '../../services/auth.service.ts';
import { t } from '../../services/i18n.service.ts';

export function AuthForgotPassword() {
    const [, navigate] = useLocation();
    const [login, setLogin] = useState('');
    const [result, setResult] = useState<ForgotPasswordResult | null>(null);
    const [loading, setLoading] = useState(false);

    useEffect(() => {
        document.title = `PlaatAuth - ${t('page.forgot_password')}`;
    }, []);

    async function handleSubmit(event: SubmitEvent) {
        event.preventDefault();
        setLoading(true);
        setResult(await forgotPassword(login));
        setLoading(false);
    }

    if (result === 'success') {
        return (
            <AuthLayout>
                <p class="login-message">{t('forgot_password.sent')}</p>
                <div class="login-actions">
                    <Button onClick={() => navigate('/login')}>
                        <IconText>
                            <LoginIcon class="is-sm" />
                            {t('forgot_password.back')}
                        </IconText>
                    </Button>
                </div>
            </AuthLayout>
        );
    }

    return (
        <AuthLayout>
            {result && (
                <div class="login-error" role="alert">
                    {t(result === 'rate_limited' ? 'forgot_password.error_rate_limited' : 'forgot_password.error')}
                </div>
            )}

            <Form onSubmit={handleSubmit}>
                <FormField id="login" label={t('login.login')}>
                    <FormInput
                        id="login"
                        type="text"
                        autocomplete="username"
                        required
                        maxLength={255}
                        value={login}
                        onInput={(e) => setLogin((e.target as HTMLInputElement).value)}
                    />
                </FormField>

                <FormActions>
                    <Link class="form-link" href="/login">
                        {t('forgot_password.back')}
                    </Link>
                    <Button type="submit" disabled={loading}>
                        <IconText>
                            <EmailOutlineIcon class="is-sm" />
                            {t('forgot_password.submit')}
                        </IconText>
                    </Button>
                </FormActions>
            </Form>
        </AuthLayout>
    );
}
