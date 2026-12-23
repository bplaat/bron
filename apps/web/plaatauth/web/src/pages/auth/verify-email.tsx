/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { Button, CheckIcon, IconText, LoadingText } from 'plaatui';
import { useEffect, useState } from 'preact/hooks';
import { useLocation } from 'wouter-preact';
import { AuthLayout } from '../../components/auth-layout.tsx';
import { $authUser, verifyEmail } from '../../services/auth.service.ts';
import { t } from '../../services/i18n.service.ts';

// Opened from a verification mail, the token is in the fragment so it never reaches the server logs
export function AuthVerifyEmail() {
    const [, navigate] = useLocation();
    const [result, setResult] = useState<'verifying' | 'verified' | 'failed'>('verifying');

    useEffect(() => {
        document.title = `PlaatAuth - ${t('page.verify_email')}`;
        const token = window.location.hash.slice(1);
        history.replaceState(null, '', window.location.pathname);
        if (!token) {
            setResult('failed');
            return;
        }
        void verifyEmail(token).then((ok) => setResult(ok ? 'verified' : 'failed'));
    }, []);

    return (
        <AuthLayout>
            {result === 'verifying' && <LoadingText>{t('verify_email.verifying')}</LoadingText>}
            {result === 'verified' && <p class="login-message">{t('verify_email.verified')}</p>}
            {result === 'failed' && (
                <div class="login-error" role="alert">
                    {t('verify_email.failed')}
                </div>
            )}
            {result !== 'verifying' && (
                <div class="login-actions">
                    <Button onClick={() => navigate($authUser.value ? '/settings' : '/login', { replace: true })}>
                        <IconText>
                            <CheckIcon class="is-sm" />
                            {t('verify_email.continue')}
                        </IconText>
                    </Button>
                </div>
            )}
        </AuthLayout>
    );
}
