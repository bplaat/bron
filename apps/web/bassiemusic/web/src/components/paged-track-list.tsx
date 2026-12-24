/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { type ComponentChildren } from 'preact';
import { useCallback } from 'preact/hooks';
import { type Track } from '../../src-gen/api.ts';
import { usePages } from '../hooks/use-pages.ts';
import { t } from '../services/i18n.service.ts';
import { collectRandomTracks, collectTracks, type TrackFilter } from '../services/library.service.ts';
import { $track, playShuffled, playTracks, togglePlay } from '../services/player.service.ts';
import { showToast } from '../services/toast.service.ts';
import { MusicNoteIcon, PlayIcon, ShuffleIcon } from './icons.tsx';
import { Empty, Loading, LoadError } from './states.tsx';
import { TrackList } from './track-list.tsx';

interface PagedTrackListProps {
    label: string;
    empty: string;
    filter: TrackFilter;
    // Shown above the list, with the number of tracks
    header: (total: number | undefined, buttons: ComponentChildren) => ComponentChildren;
}

// A list of tracks of any length, only the rows in view are loaded
export function PagedTrackList({ label, empty, filter, header }: PagedTrackListProps) {
    const { total, error, get, loadRange, retry } = usePages<Track>('/api/tracks', filter);
    const handleRange = useCallback(loadRange, [filter]);

    // Starts directly with the rows that are loaded and gets the tracks after them in the background
    function play(index: number) {
        const track = get(index);
        if (!track) return;
        if ($track.value?.id === track.id) {
            togglePlay();
            return;
        }
        const tracks = [track];
        for (let next = get(index + 1); next; next = get(index + tracks.length)) tracks.push(next);
        void playTracks(tracks, 0, () => collectTracks(filter, index + tracks.length));
    }

    async function shuffle() {
        const tracks = await collectRandomTracks(filter, total!).catch(() => null);
        if (tracks) playShuffled(tracks);
        else showToast(t('app.load_error'), { error: true });
    }

    const buttons = (
        <>
            <button class="button" type="button" disabled={!total} onClick={() => play(0)}>
                <PlayIcon />
                <span>{t('player.play')}</span>
            </button>
            <button class="button" type="button" disabled={!total} onClick={() => void shuffle()}>
                <ShuffleIcon />
                <span>{t('player.shuffle')}</span>
            </button>
        </>
    );

    return (
        <>
            {header(total, buttons)}
            {error !== undefined ? (
                <LoadError error={error} onRetry={retry} />
            ) : total === undefined ? (
                <Loading />
            ) : total === 0 ? (
                <Empty icon={MusicNoteIcon} title={empty} />
            ) : (
                <TrackList
                    label={label}
                    count={total}
                    row={(index) => {
                        const track = get(index);
                        return track && { key: track.id, track };
                    }}
                    onPlay={play}
                    onRange={handleRange}
                />
            )}
        </>
    );
}
