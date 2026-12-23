/*
 * Copyright (c) 2025-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { NotFoundPage } from 'plaatui';
import { useEffect } from 'preact/hooks';
import { useLocation } from 'wouter-preact';
import { t } from '../services/i18n.service.ts';

export function NotFound() {
    const [, navigate] = useLocation();

    useEffect(() => {
        document.title = `PlaatNotes - ${t('page.notfound')}`;
    }, []);

    return (
        <NotFoundPage message={t('notfound.message')} homeLabel={t('notfound.go_home')} onHome={() => navigate('/')} />
    );
}
