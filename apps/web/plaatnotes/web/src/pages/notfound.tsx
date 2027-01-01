/*
 * Copyright (c) 2025-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { NotFoundPage, useTitle } from 'plaatui';
import { useLocation } from 'wouter-preact';
import { t } from '../services/i18n.service.ts';

export function NotFound() {
    const [, navigate] = useLocation();

    useTitle(t('page.notfound'));

    return (
        <NotFoundPage message={t('notfound.message')} homeLabel={t('notfound.go_home')} onHome={() => navigate('/')} />
    );
}
