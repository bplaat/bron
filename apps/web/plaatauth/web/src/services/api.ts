/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { createApi } from 'plaatui';
import { $authUser } from './auth.service.ts';
import { t } from './i18n.service.ts';

// Every API request carries the CSRF header, the session itself is an HttpOnly cookie
export const { apiFetch, apiJson } = createApi({
    csrf: 'PlaatAuth',
    onUnauthorized: () => ($authUser.value = null),
    loadErrorMessage: () => t('app.load_error'),
});
