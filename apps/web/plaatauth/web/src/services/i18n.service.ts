/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { createI18n } from 'plaatui';
import en from '../i18n/en.json';
import nl from '../i18n/nl.json';

export const { $language, setLanguage, t, errorText, formatDate } = createI18n({ en, nl });
