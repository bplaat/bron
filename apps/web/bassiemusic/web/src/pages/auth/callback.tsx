/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { useEffect, useState } from 'preact/hooks';
import { AuthLayout } from '../../components/auth-layout.tsx';
import { Loading } from '../../components/states.tsx';
import { navigate } from '../../navigation.ts';
import { finishOidcLogin, type OidcLoginResult } from '../../services/auth.service.ts';
import { t } from '../../services/i18n.service.ts';

export function CallbackPage() {
    const [result, setResult] = useState<OidcLoginResult | null>(null);

    useEffect(() => {
        const params = new URLSearchParams(window.location.search);
        const code = params.get('code');
        const state = params.get('state');
        if (!code || !state) {
            setResult({ type: 'error' });
            return;
        }
        void finishOidcLogin(code, state).then((result) => {
            if (result.type === 'success') navigate('/', { replace: true });
            else setResult(result);
        });
    }, []);

    if (!result) {
        return (
            <AuthLayout title={t('login.title')}>
                <Loading>{t('login.submitting')}</Loading>
            </AuthLayout>
        );
    }

    // The app is only opened with a tap, so a login started by someone else is not handed over unseen
    if (result.type === 'app') {
        return (
            <AuthLayout title={t('login.title')} text={t('login.app_help')}>
                <button class="button is-link" type="button" onClick={() => (window.location.href = result.url)}>
                    {t('login.app_open')}
                </button>
            </AuthLayout>
        );
    }

    return (
        <AuthLayout
            title={t('login.title')}
            message={{ text: t(result.type === 'rejected' ? 'login.oidc_rejected' : 'login.oidc_error'), error: true }}
        >
            <button class="button" type="button" onClick={() => navigate('/', { replace: true })}>
                {t('login.back')}
            </button>
        </AuthLayout>
    );
}
