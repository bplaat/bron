/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { AppsIcon, Button, IconText } from 'plaatui';
import { useEffect } from 'preact/hooks';
import { useLocation, useSearch } from 'wouter-preact';
import { AuthLayout } from '../../components/auth-layout.tsx';
import { t } from '../../services/i18n.service.ts';

export function AuthDenied() {
    const [, navigate] = useLocation();
    const app = new URLSearchParams(useSearch()).get('app') ?? '';

    useEffect(() => {
        document.title = `PlaatAuth - ${t('page.denied')}`;
    }, []);

    return (
        <AuthLayout>
            <div class="login-error" role="alert">
                {t('denied.message', app)}
            </div>
            <div class="login-actions">
                <Button onClick={() => navigate('/', { replace: true })}>
                    <IconText>
                        <AppsIcon class="is-sm" />
                        {t('denied.home')}
                    </IconText>
                </Button>
            </div>
        </AuthLayout>
    );
}
