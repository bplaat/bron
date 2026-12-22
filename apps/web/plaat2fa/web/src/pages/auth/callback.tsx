/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { Button, IconText, LoadingText, LoginIcon } from 'plaatui';
import { useEffect, useState } from 'preact/hooks';
import { useLocation } from 'wouter-preact';
import { AuthLayout } from '../../components/auth-layout.tsx';
import { finishOidcLogin, type OidcLoginResult } from '../../services/auth.service.ts';
import { t } from '../../services/i18n.service.ts';

export function AuthCallback() {
    const [result, setResult] = useState<Exclude<OidcLoginResult, { type: 'success' }> | null>(null);
    const [, navigate] = useLocation();

    useEffect(() => {
        document.title = `Plaat2FA - ${t('page.login')}`;
        const params = new URLSearchParams(window.location.search);
        const code = params.get('code');
        const state = params.get('state');
        if (!code || !state) {
            setResult({ type: 'error' });
            return;
        }
        void finishOidcLogin({ code, state }).then((result) => {
            if (result.type === 'success') {
                navigate('/', { replace: true });
                return;
            }
            // The browser may block opening the app without a tap, so the button stays
            if (result.type === 'app') window.location.href = result.url;
            setResult(result);
        });
    }, []);

    if (result?.type === 'app') {
        return (
            <AuthLayout>
                <div class="login-message">{t('login.app_message')}</div>
                <div class="login-oidc">
                    <Button onClick={() => (window.location.href = result.url)}>
                        <IconText>
                            <LoginIcon class="is-sm" />
                            {t('login.app_open')}
                        </IconText>
                    </Button>
                </div>
            </AuthLayout>
        );
    }

    return (
        <AuthLayout>
            {result ? (
                <>
                    <div class="login-error">
                        {t(result.type === 'rejected' ? 'login.oidc_error_rejected' : 'login.oidc_error')}
                    </div>
                    <div class="login-oidc">
                        <Button onClick={() => navigate('/', { replace: true })}>
                            <IconText>
                                <LoginIcon class="is-sm" />
                                {t('login.back')}
                            </IconText>
                        </Button>
                    </div>
                </>
            ) : (
                <div class="login-message">
                    <LoadingText>{t('login.submitting')}</LoadingText>
                </div>
            )}
        </AuthLayout>
    );
}
