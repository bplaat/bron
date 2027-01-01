/*
 * Copyright (c) 2026-2027 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { useSignal } from '@preact/signals';
import { Button, IconText, LoadingText, LoginIcon, useTitle } from 'plaatui';
import { useEffect } from 'preact/hooks';
import { useLocation } from 'wouter-preact';
import { AuthLayout } from '../auth-layout.tsx';
import { finishOidcLogin, type OidcLoginResult } from '../auth.ts';
import { accountConfig } from '../config.ts';

export function OidcCallbackPage() {
    const { t } = accountConfig().i18n;
    const result = useSignal<Exclude<OidcLoginResult, { type: 'success' }> | null>(null);
    const [, navigate] = useLocation();
    useTitle(t('page.login'));

    useEffect(() => {
        const params = new URLSearchParams(window.location.search);
        const code = params.get('code');
        const state = params.get('state');
        if (!code || !state) {
            result.value = { type: 'error' };
            return;
        }
        void finishOidcLogin(code, state).then((value) => {
            if (value.type === 'success') navigate('/', { replace: true });
            // The app is only opened with a tap, so a login started by someone else isn't handed over unseen
            else result.value = value;
        });
    }, []);

    const value = result.value;
    if (value?.type === 'app') {
        return (
            <AuthLayout>
                <div class="login-message">{t('login.app_message')}</div>
                <div class="login-oidc">
                    <Button onClick={() => (window.location.href = value.url)}>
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
            {value ? (
                <>
                    <div class="login-error" role="alert">
                        {t(value.type === 'rejected' ? 'login.oidc_error_rejected' : 'login.oidc_error')}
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
