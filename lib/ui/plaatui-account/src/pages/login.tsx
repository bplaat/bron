/*
 * Copyright (c) 2026-2027 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { useSignal } from '@preact/signals';
import {
    bindValue,
    Button,
    Form,
    FormActions,
    FormField,
    FormInput,
    IconText,
    LoginIcon,
    SecondaryButton,
    useTitle,
} from 'plaatui';
import { Link, useLocation } from 'wouter-preact';
import { AuthLayout } from '../auth-layout.tsx';
import { $authConfig, login, type LoginResult, loginWithOidc } from '../auth.ts';
import { accountConfig } from '../config.ts';

const ERROR_KEYS = {
    error: 'login.error',
    rate_limited: 'login.error_rate_limited',
    failed: 'forgot_password.error',
} as const;

export function LoginPage() {
    const { t } = accountConfig().i18n;
    const email = useSignal('');
    const password = useSignal('');
    const error = useSignal<Exclude<LoginResult, 'success'> | null>(null);
    const loading = useSignal(false);
    const [, navigate] = useLocation();
    const { passwordEnabled, passwordResetEnabled, oidcName } = $authConfig.value;
    useTitle(t('page.login'));

    async function handleSubmit(event: SubmitEvent) {
        event.preventDefault();
        error.value = null;
        loading.value = true;
        const result = await login(email.value, password.value);
        loading.value = false;
        if (result === 'success') navigate('/');
        else error.value = result;
    }

    const OidcButton = passwordEnabled ? SecondaryButton : Button;
    return (
        <AuthLayout>
            {error.value && (
                <div class="login-error" role="alert">
                    {t(ERROR_KEYS[error.value])}
                </div>
            )}

            {passwordEnabled && (
                <Form onSubmit={handleSubmit}>
                    <FormField id="email" label={t('login.email')}>
                        <FormInput
                            id="email"
                            type="email"
                            autocomplete="username"
                            required
                            placeholder={t('login.email_placeholder')}
                            {...bindValue(email)}
                        />
                    </FormField>

                    <FormField id="password" label={t('login.password')}>
                        <FormInput
                            id="password"
                            type="password"
                            autocomplete="current-password"
                            required
                            placeholder="••••••••"
                            {...bindValue(password)}
                        />
                    </FormField>

                    <FormActions>
                        {passwordResetEnabled && (
                            <Link class="form-link" href="/auth/forgot-password">
                                {t('login.forgot_password')}
                            </Link>
                        )}
                        <Button type="submit" disabled={loading.value}>
                            <IconText>
                                <LoginIcon class="is-sm" />
                                {loading.value ? t('login.submitting') : t('login.submit')}
                            </IconText>
                        </Button>
                    </FormActions>
                </Form>
            )}

            {passwordEnabled && oidcName && <div class="login-divider">{t('login.or')}</div>}

            {oidcName && (
                <div class="login-oidc">
                    <OidcButton onClick={loginWithOidc}>
                        <IconText>
                            <LoginIcon class="is-sm" />
                            {t('login.oidc_submit', oidcName)}
                        </IconText>
                    </OidcButton>
                </div>
            )}
        </AuthLayout>
    );
}
