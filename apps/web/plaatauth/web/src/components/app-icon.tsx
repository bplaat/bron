/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import './app-icon.css';

/** The uploaded icon of an app, or its first letter */
export function AppIcon({
    app,
    size,
}: {
    app: { id: string; name: string; hasIcon: boolean };
    size?: 'small' | 'tiny';
}) {
    const sizeClass = size ? ` is-${size}` : '';
    return app.hasIcon ? (
        <img class={`app-icon${sizeClass}`} src={`/api/apps/${app.id}/icon`} alt="" />
    ) : (
        <span class={`app-icon is-letter${sizeClass}`}>{app.name[0]?.toUpperCase()}</span>
    );
}
