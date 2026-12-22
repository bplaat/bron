/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import './app-icon.css';

/** The uploaded icon of an app, or its first letter */
export function AppIcon({ app, small }: { app: { id: string; name: string; hasIcon: boolean }; small?: boolean }) {
    const size = small ? ' is-small' : '';
    return app.hasIcon ? (
        <img class={`app-icon${size}`} src={`/api/apps/${app.id}/icon`} alt="" />
    ) : (
        <span class={`app-icon is-letter${size}`}>{app.name[0]?.toUpperCase()}</span>
    );
}
