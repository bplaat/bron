/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { useState } from 'preact/hooks';
import { AuthLayout } from '../../components/auth-layout.tsx';
import { SubmitButton, TextField } from '../../components/form.tsx';
import { LoginIcon } from '../../components/icons.tsx';
import { navigate } from '../../navigation.ts';
import { $authConfig, login, type LoginResult, loginWithOidc } from '../../services/auth.service.ts';
import { t } from '../../services/i18n.service.ts';
import { cx } from '../../utils.ts';

const ERROR_KEYS = {
    error: 'login.error',
    rate_limited: 'login.rate_limited',
    failed: 'login.failed',
} as const;

export function LoginPage() {
    const [email, setEmail] = useState('');
    const [password, setPassword] = useState('');
    const [error, setError] = useState<Exclude<LoginResult, 'success'> | null>(null);
    const [loading, setLoading] = useState(false);
    const { passwordEnabled, passwordResetEnabled, oidcName } = $authConfig.value;

    async function handleSubmit(event: Event) {
        event.preventDefault();
        setLoading(true);
        const result = await login(email, password);
        setLoading(false);
        // The page that was asked for shows after logging in
        if (result !== 'success') setError(result);
    }

    return (
        <AuthLayout
            title={t('login.title')}
            text={t('login.help')}
            message={error && { text: t(ERROR_KEYS[error]), error: true }}
        >
            {passwordEnabled && (
                <form onSubmit={handleSubmit}>
                    <TextField
                        id="email"
                        label={t('user.email')}
                        type="email"
                        autocomplete="username"
                        autofocus
                        required
                        value={email}
                        onValue={setEmail}
                    />
                    <TextField
                        id="password"
                        label={t('login.password')}
                        type="password"
                        autocomplete="current-password"
                        required
                        value={password}
                        onValue={setPassword}
                    />
                    <div class="auth-buttons">
                        <SubmitButton loading={loading}>{t('login.submit')}</SubmitButton>
                        {passwordResetEnabled && (
                            <button class="link" type="button" onClick={() => navigate('/auth/forgot-password')}>
                                {t('login.forgot')}
                            </button>
                        )}
                    </div>
                </form>
            )}
            {oidcName && (
                <button
                    class={cx('button is-fullwidth oidc-button', !passwordEnabled && 'is-link')}
                    type="button"
                    onClick={loginWithOidc}
                >
                    <LoginIcon />
                    <span>{t('login.oidc', oidcName)}</span>
                </button>
            )}
        </AuthLayout>
    );
}
