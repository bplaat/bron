/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { useState } from 'preact/hooks';
import { AuthLayout } from '../../components/auth-layout.tsx';
import { SubmitButton, TextField } from '../../components/form.tsx';
import { navigate } from '../../navigation.ts';
import { forgotPassword, type ForgotPasswordResult } from '../../services/auth.service.ts';
import { t } from '../../services/i18n.service.ts';

const MESSAGE_KEYS = {
    success: 'forgot.sent',
    error: 'login.failed',
    rate_limited: 'forgot.rate_limited',
} as const;

export function ForgotPasswordPage() {
    const [email, setEmail] = useState('');
    const [result, setResult] = useState<ForgotPasswordResult | null>(null);
    const [loading, setLoading] = useState(false);

    async function handleSubmit(event: Event) {
        event.preventDefault();
        setLoading(true);
        setResult(await forgotPassword(email));
        setLoading(false);
    }

    const back = (
        <button class="link" type="button" onClick={() => navigate('/')}>
            {t('login.back')}
        </button>
    );
    return (
        <AuthLayout
            title={t('forgot.title')}
            message={result && { text: t(MESSAGE_KEYS[result]), error: result !== 'success' }}
        >
            {result === 'success' ? (
                back
            ) : (
                <form onSubmit={handleSubmit}>
                    <TextField
                        id="email"
                        label={t('user.email')}
                        type="email"
                        autocomplete="email"
                        autofocus
                        required
                        value={email}
                        onValue={setEmail}
                    />
                    <div class="auth-buttons">
                        <SubmitButton loading={loading}>{t('forgot.submit')}</SubmitButton>
                        {back}
                    </div>
                </form>
            )}
        </AuthLayout>
    );
}
