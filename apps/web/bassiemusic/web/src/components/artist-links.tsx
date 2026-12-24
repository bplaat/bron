/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { type ArtistRef } from '../../src-gen/api.ts';

// The artists with links to their pages, or the credit in the file when they are unknown
export function ArtistLinks({ artists, fallback }: { artists: ArtistRef[]; fallback: string }) {
    if (artists.length === 0) return <>{fallback}</>;
    return (
        <>
            {artists.map((artist, index) => (
                <span key={artist.id}>
                    {index > 0 && ', '}
                    <a href={`/artists/${artist.id}`}>{artist.name}</a>
                </span>
            ))}
        </>
    );
}
