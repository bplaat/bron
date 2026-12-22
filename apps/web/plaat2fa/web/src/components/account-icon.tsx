/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { cx } from 'plaatui';
import './account-icon.css';

const COLOR_COUNT = 8;

// A stable color for each service name
function colorIndex(name: string): number {
    let hash = 0;
    for (const c of name) hash = (hash * 31 + c.charCodeAt(0)) | 0;
    return Math.abs(hash) % COLOR_COUNT;
}

export function AccountIcon({ service, icon, large }: { service: string; icon?: string; large?: boolean }) {
    if (icon) return <img class={cx('account-icon', large && 'is-large')} src={icon} alt="" />;
    return (
        <span
            class={cx('account-icon', 'is-letter', `is-color-${colorIndex(service)}`, large && 'is-large')}
            aria-hidden="true"
        >
            {(service.trim()[0] ?? '?').toUpperCase()}
        </span>
    );
}
