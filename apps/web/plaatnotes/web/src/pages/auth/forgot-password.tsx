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
    const [email, setEmail] = useState('');
    const [result, setResult] = useState<ForgotPasswordResult | null>(null);
    const [loading, setLoading] = useState(false);

    useEffect(() => {
        document.title = `PlaatNotes - ${t('page.forgot_password')}`;
    }, []);

    async function handleSubmit(event: SubmitEvent) {
        event.preventDefault();
        setLoading(true);
        setResult(await forgotPassword(email));
        setLoading(false);
    }

    if (result === 'success') {
        return (
            <AuthLayout>
                <p class="login-message">{t('forgot_password.sent')}</p>
                <div class="login-actions">
                    <Button onClick={() => navigate('/')}>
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
                <FormField id="email" label={t('login.email')}>
                    <FormInput
                        id="email"
                        type="email"
                        autocomplete="email"
                        required
                        maxLength={255}
                        placeholder={t('login.email_placeholder')}
                        value={email}
                        onInput={(e) => setEmail((e.target as HTMLInputElement).value)}
                    />
                </FormField>

                <FormActions>
                    <Link class="form-link" href="/">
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
