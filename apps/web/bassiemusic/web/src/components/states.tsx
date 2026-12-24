/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { type ComponentChildren } from 'preact';
import { t } from '../services/i18n.service.ts';
import { AlertIcon, RefreshIcon } from './icons.tsx';

export function Loading({ children = t('app.loading') }: { children?: ComponentChildren }) {
    return (
        <div class="state" role="status">
            <span class="loader" />
            <p>{children}</p>
        </div>
    );
}

export function Empty({ icon: Icon, title, children }: EmptyProps) {
    return (
        <div class="state">
            <Icon class="is-huge" />
            <p class="title is-5">{title}</p>
            {children}
        </div>
    );
}

interface EmptyProps {
    icon: typeof AlertIcon;
    title: string;
    children?: ComponentChildren;
}

// Shown in place of something that could not load, error is the HTTP status
export function LoadError({ error, onRetry }: { error: number; onRetry: () => void }) {
    if (error === 404 || error === 403) {
        return (
            <Empty icon={AlertIcon} title={t('app.not_found')}>
                <a class="button" href="/">
                    {t('app.go_home')}
                </a>
            </Empty>
        );
    }
    return (
        <Empty icon={AlertIcon} title={t(error === 503 || error === 0 ? 'app.unreachable' : 'app.load_error')}>
            <button class="button" type="button" onClick={onRetry}>
                <RefreshIcon />
                <span>{t('app.retry')}</span>
            </button>
        </Empty>
    );
}
