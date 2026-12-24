/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { useEffect } from 'preact/hooks';
import { type UserTheme } from '../../src-gen/api.ts';

const THEME_KEY = 'theme';
const media = window.matchMedia('(prefers-color-scheme: dark)');

function applyTheme(theme: UserTheme) {
    document.documentElement.dataset.theme = theme === 'system' ? (media.matches ? 'dark' : 'light') : theme;
}

// Start with the theme of the last time, as the user is not known yet
applyTheme((localStorage.getItem(THEME_KEY) as UserTheme | null) ?? 'system');

export function useTheme(theme: UserTheme | undefined) {
    useEffect(() => {
        if (!theme) return;
        localStorage.setItem(THEME_KEY, theme);
        const apply = () => applyTheme(theme);
        apply();
        media.addEventListener('change', apply);
        return () => media.removeEventListener('change', apply);
    }, [theme]);
}
