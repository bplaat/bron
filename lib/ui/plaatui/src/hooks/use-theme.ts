/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { useEffect } from 'preact/hooks';

export type Theme = 'system' | 'light' | 'dark';

// Sets the `dark` class of the page for the theme, `system` follows the setting of the device
export function useTheme(theme: Theme) {
    useEffect(() => {
        const media = window.matchMedia('(prefers-color-scheme: dark)');
        function apply() {
            document.documentElement.classList.toggle(
                'dark',
                theme === 'dark' || (theme === 'system' && media.matches),
            );
        }
        apply();
        if (theme !== 'system') return;
        media.addEventListener('change', apply);
        return () => media.removeEventListener('change', apply);
    }, [theme]);
}
