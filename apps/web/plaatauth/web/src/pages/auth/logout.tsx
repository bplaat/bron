/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { Button, IconText, LoginIcon, LogoutIcon, SecondaryButton } from 'plaatui';
import { useEffect, useState } from 'preact/hooks';
import { useLocation, useSearch } from 'wouter-preact';
import { AuthLayout } from '../../components/auth-layout.tsx';
import { $authUser, logout } from '../../services/auth.service.ts';
import { t } from '../../services/i18n.service.ts';

// Logout confirmation for apps that end the session, the server checks where it may return to
export function AuthLogout() {
    const [, navigate] = useLocation();
    const params = new URLSearchParams(useSearch());
    const [loading, setLoading] = useState(false);
    const [done, setDone] = useState(false);
    const [failed, setFailed] = useState(false);

    useEffect(() => {
        document.title = `PlaatAuth - ${t('page.logout')}`;
    }, []);

    async function handleLogout() {
        setLoading(true);
        const response = await logout({
            clientId: params.get('client_id') ?? undefined,
            postLogoutRedirectUri: params.get('post_logout_redirect_uri') ?? undefined,
            state: params.get('state') ?? undefined,
        });
        if (response?.redirectUrl) {
            window.location.assign(response.redirectUrl);
        } else {
            setLoading(false);
            setDone(response !== null);
            setFailed(response === null);
        }
    }

    if (!$authUser.value || done) {
        return (
            <AuthLayout>
                <p class="login-message">{t('logout.done')}</p>
                <div class="login-actions">
                    <Button onClick={() => navigate('/login', { replace: true })}>
                        <IconText>
                            <LoginIcon class="is-sm" />
                            {t('logout.login_again')}
                        </IconText>
                    </Button>
                </div>
            </AuthLayout>
        );
    }

    return (
        <AuthLayout>
            {failed && (
                <div class="login-error" role="alert">
                    {t('forgot_password.error')}
                </div>
            )}
            <p class="login-message">{t('logout.confirm', $authUser.value.name)}</p>
            <div class="login-actions">
                <SecondaryButton onClick={() => navigate('/', { replace: true })}>{t('dialog.cancel')}</SecondaryButton>
                <Button onClick={handleLogout} disabled={loading}>
                    <IconText>
                        <LogoutIcon class="is-sm" />
                        {t('nav.logout')}
                    </IconText>
                </Button>
            </div>
        </AuthLayout>
    );
}
