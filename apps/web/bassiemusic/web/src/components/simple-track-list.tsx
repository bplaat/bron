/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { type Track } from '../../src-gen/api.ts';
import { $track, playTracks, togglePlay } from '../services/player.service.ts';
import { TrackList, type TrackRow } from './track-list.tsx';
import { type TrackMenuContext } from './track-menu.tsx';

interface SimpleTrackListProps {
    label: string;
    tracks: Track[];
    // Shows the discs and track numbers of the album
    album?: boolean;
    onMove?: (from: number, to: number) => void;
    menuContext?: (index: number) => TrackMenuContext;
}

// Plays a track of a list, or pauses it when it is already playing
export function playFromList(tracks: Track[], index: number) {
    if ($track.value?.id === tracks[index].id) togglePlay();
    else void playTracks(tracks, index);
}

// A list with all of its tracks loaded
export function SimpleTrackList({ label, tracks, album, onMove, menuContext }: SimpleTrackListProps) {
    const rows: (TrackRow & { index: number })[] = [];
    const seen = new Map<string, number>();
    const multiDisc = album && new Set(tracks.map((track) => track.disc)).size > 1;
    tracks.forEach((track, index) => {
        if (multiDisc && track.disc !== tracks[index - 1]?.disc) {
            rows.push({ key: `disc-${track.disc}`, disc: track.disc, index });
        }
        // A track can be in a playlist more than once
        const count = seen.get(track.id) ?? 0;
        seen.set(track.id, count + 1);
        rows.push({ key: `${track.id}-${count}`, track, number: album ? track.track : index + 1, index });
    });
    return (
        <TrackList
            label={label}
            variant={album ? 'album' : undefined}
            count={rows.length}
            row={(index) => rows[index]}
            onPlay={(index) => playFromList(tracks, rows[index].index)}
            onMove={onMove}
            menuContext={menuContext}
        />
    );
}
