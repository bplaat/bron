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
    const [error, setError] = useState<Exclude<OidcLoginResult, 'success'> | null>(null);
    const [, navigate] = useLocation();

    useEffect(() => {
        document.title = `PlaatNotes - ${t('page.login')}`;
        const params = new URLSearchParams(window.location.search);
        const code = params.get('code');
        const state = params.get('state');
        if (!code || !state) {
            setError('error');
            return;
        }
        void finishOidcLogin({ code, state }).then((result) => {
            if (result === 'success') {
                navigate('/', { replace: true });
            } else {
                setError(result);
            }
        });
    }, []);

    return (
        <AuthLayout>
            {error ? (
                <>
                    <div class="login-error" role="alert">
                        {t(error === 'rejected' ? 'login.oidc_error_rejected' : 'login.oidc_error')}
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
