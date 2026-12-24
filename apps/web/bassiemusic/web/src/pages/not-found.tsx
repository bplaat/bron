/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { LoadError } from '../components/states.tsx';
import { usePageTitle } from '../navigation.ts';
import { t } from '../services/i18n.service.ts';

export function NotFoundPage() {
    usePageTitle(t('app.not_found'));
    return <LoadError error={404} onRetry={() => {}} />;
}
