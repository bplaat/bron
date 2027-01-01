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
    LoginIcon,
    useTitle,
} from 'plaatui';
import { Link, useLocation } from 'wouter-preact';
import { AuthLayout } from '../auth-layout.tsx';
import { forgotPassword, type ForgotPasswordResult } from '../auth.ts';
import { accountConfig } from '../config.ts';

export function ForgotPasswordPage() {
    const { t } = accountConfig().i18n;
    const [, navigate] = useLocation();
    const email = useSignal('');
    const result = useSignal<ForgotPasswordResult | null>(null);
    const loading = useSignal(false);
    useTitle(t('page.forgot_password'));

    async function handleSubmit(event: SubmitEvent) {
        event.preventDefault();
        loading.value = true;
        result.value = await forgotPassword(email.value);
        loading.value = false;
    }

    if (result.value === 'success') {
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
            {result.value && (
                <div class="login-error" role="alert">
                    {t(
                        result.value === 'rate_limited'
                            ? 'forgot_password.error_rate_limited'
                            : 'forgot_password.error',
                    )}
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
                        {...bindValue(email)}
                    />
                </FormField>

                <FormActions>
                    <Link class="form-link" href="/">
                        {t('forgot_password.back')}
                    </Link>
                    <Button type="submit" disabled={loading.value}>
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
