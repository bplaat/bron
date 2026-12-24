/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { useLocation } from 'wouter-preact';
import { cx } from '../utils.ts';

// Tabs that are links to other pages, with the label by url
export function Tabs({ tabs, label }: { tabs: Record<string, string>; label: string }) {
    const [path] = useLocation();
    return (
        <nav class="tabs" aria-label={label}>
            <ul>
                {Object.entries(tabs).map(([href, label]) => (
                    <li key={href} class={cx(path === href && 'is-active')}>
                        <a href={href} aria-current={path === href ? 'page' : undefined}>
                            {label}
                        </a>
                    </li>
                ))}
            </ul>
        </nav>
    );
}
