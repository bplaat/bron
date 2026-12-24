/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { useEffect, useState } from 'preact/hooks';
import { type Playlist, type Track } from '../../src-gen/api.ts';
import { t, tn } from '../services/i18n.service.ts';
import { $playlists, addToPlaylist, loadPlaylists } from '../services/playlists.service.ts';
import { cx } from '../utils.ts';
import { CoverCollage } from './cover.tsx';
import { Dialog } from './dialog.tsx';
import { PlusIcon } from './icons.tsx';
import { PlaylistDialog } from './playlist-dialog.tsx';

export function AddToPlaylistDialog({ tracks, onClose }: { tracks: Track[]; onClose: () => void }) {
    const [query, setQuery] = useState('');
    const [creating, setCreating] = useState(false);
    const [loadingId, setLoadingId] = useState<string | null>(null);
    const trackIds = tracks.map((track) => track.id);
    const playlists = $playlists.value.filter(({ name }) => name.toLowerCase().includes(query.trim().toLowerCase()));

    useEffect(() => void loadPlaylists(), []);

    async function add(playlist: Playlist) {
        setLoadingId(playlist.id);
        const added = await addToPlaylist(playlist, trackIds);
        setLoadingId(null);
        if (added) onClose();
    }

    if (creating) return <PlaylistDialog trackIds={trackIds} onClose={onClose} />;

    return (
        <Dialog title={t('track.add_playlist')} onClose={onClose}>
            {$playlists.value.length > 0 && (
                <input
                    class="input"
                    type="search"
                    placeholder={t('playlist.search')}
                    aria-label={t('playlist.search')}
                    value={query}
                    onInput={(event) => setQuery(event.currentTarget.value)}
                />
            )}
            <div class="pick-list">
                <button class="dropdown-item" type="button" onClick={() => setCreating(true)}>
                    <span class="cover pick-list-icon">
                        <PlusIcon />
                    </span>
                    <strong>{t('playlist.create')}</strong>
                </button>
                {playlists.map((playlist) => (
                    <button
                        key={playlist.id}
                        class={cx('dropdown-item', loadingId === playlist.id && 'is-disabled')}
                        type="button"
                        disabled={loadingId !== null}
                        onClick={() => void add(playlist)}
                    >
                        <CoverCollage coverIds={playlist.coverIds} />
                        <span class="ellipsis">
                            <strong>{playlist.name}</strong>
                            <span>{tn('count.tracks', playlist.trackCount)}</span>
                        </span>
                    </button>
                ))}
            </div>
        </Dialog>
    );
}
