/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { Button, Form, FormActions, FormField, FormInput, IconText, LoginIcon } from 'plaatui';
import { useEffect, useState } from 'preact/hooks';
import { Link, useLocation, useSearch } from 'wouter-preact';
import { AuthLayout } from '../../components/auth-layout.tsx';
import {
    $authUser,
    $passwordResetEnabled,
    continueTo,
    login,
    loginMfa,
    type LoginResult,
    safeNext,
} from '../../services/auth.service.ts';
import { t } from '../../services/i18n.service.ts';

type LoginError = 'error' | 'rate_limited' | 'failed';

export function AuthLogin() {
    const [location, navigate] = useLocation();
    const params = new URLSearchParams(useSearch());
    // A page that needed a login returns to itself, the login page to its next parameter
    const next = location === '/login' ? safeNext(params.get('next')) : safeNext(location + window.location.search);
    const force = params.get('force') === '1';

    const [loginName, setLoginName] = useState('');
    const [password, setPassword] = useState('');
    const [mfaToken, setMfaToken] = useState<string | null>(null);
    const [code, setCode] = useState('');
    const [error, setError] = useState<LoginError | null>(null);
    const [loading, setLoading] = useState(false);

    useEffect(() => {
        document.title = `PlaatAuth - ${t('page.login')}`;
    }, []);

    // Already logged in: continue, unless an app asks to log in again
    useEffect(() => {
        if ($authUser.value && !force) continueTo(next, navigate);
    }, []);

    function handleResult(result: LoginResult) {
        if (result.type === 'success') {
            continueTo(next, navigate);
        } else if (result.type === 'mfa') {
            setMfaToken(result.mfaToken);
            setError(null);
        } else {
            setError(result.type);
        }
    }

    async function handleSubmit(event: SubmitEvent) {
        event.preventDefault();
        setError(null);
        setLoading(true);
        const result = mfaToken ? await loginMfa(mfaToken, code) : await login(loginName, password);
        setLoading(false);
        // A pending MFA login ends after too many attempts, then start over
        if (mfaToken && result.type === 'error') setCode('');
        handleResult(result);
    }

    function restart() {
        setMfaToken(null);
        setCode('');
        setPassword('');
        setError(null);
    }

    return (
        <AuthLayout>
            {error && (
                <div class="login-error" role="alert">
                    {t(
                        error === 'rate_limited'
                            ? 'login.error_rate_limited'
                            : error === 'failed'
                              ? 'forgot_password.error'
                              : mfaToken
                                ? 'login.mfa_error'
                                : 'login.error',
                    )}
                </div>
            )}

            <Form onSubmit={handleSubmit}>
                {mfaToken ? (
                    <FormField id="code" label={t('login.mfa_code')}>
                        <FormInput
                            id="code"
                            type="text"
                            inputMode="numeric"
                            autocomplete="one-time-code"
                            required
                            autoFocus
                            maxLength={32}
                            value={code}
                            onInput={(e) => setCode((e.target as HTMLInputElement).value)}
                        />
                        <p class="help">{t('login.mfa_help')}</p>
                    </FormField>
                ) : (
                    <>
                        <FormField id="login" label={t('login.login')}>
                            <FormInput
                                id="login"
                                type="text"
                                autocomplete="username"
                                required
                                maxLength={255}
                                value={loginName}
                                onInput={(e) => setLoginName((e.target as HTMLInputElement).value)}
                            />
                        </FormField>

                        <FormField id="password" label={t('login.password')}>
                            <FormInput
                                id="password"
                                type="password"
                                autocomplete="current-password"
                                required
                                maxLength={128}
                                placeholder="••••••••"
                                value={password}
                                onInput={(e) => setPassword((e.target as HTMLInputElement).value)}
                            />
                        </FormField>
                    </>
                )}

                <FormActions>
                    {mfaToken ? (
                        <button type="button" class="form-link" onClick={restart}>
                            {t('login.back')}
                        </button>
                    ) : (
                        $passwordResetEnabled.value && (
                            <Link class="form-link" href="/forgot-password">
                                {t('login.forgot_password')}
                            </Link>
                        )
                    )}
                    <Button type="submit" disabled={loading}>
                        <IconText>
                            <LoginIcon class="is-sm" />
                            {loading ? t('login.submitting') : mfaToken ? t('login.verify') : t('login.submit')}
                        </IconText>
                    </Button>
                </FormActions>
            </Form>
        </AuthLayout>
    );
}
