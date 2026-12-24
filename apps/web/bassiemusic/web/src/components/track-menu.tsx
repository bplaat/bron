/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { signal } from '@preact/signals';
import { type Track } from '../../src-gen/api.ts';
import { t } from '../services/i18n.service.ts';
import { isLiked, toggleLike } from '../services/library.service.ts';
import { downloadTrack } from '../services/media.service.ts';
import { addToQueue, playNext } from '../services/player.service.ts';
import { isDesktop } from '../services/session.service.ts';
import { AddToPlaylistDialog } from './add-to-playlist-dialog.tsx';
import {
    AlbumIcon,
    ArtistIcon,
    CloseIcon,
    DownloadIcon,
    HeartIcon,
    HeartOutlineIcon,
    InfoIcon,
    PlaylistMusicIcon,
    PlaylistPlayIcon,
    PlaylistPlusIcon,
    PlaylistRemoveIcon,
} from './icons.tsx';
import { type MenuEntry } from './menu.tsx';
import { TrackDialog } from './track-dialog.tsx';

export interface TrackMenuContext {
    removeFromQueue?: () => void;
    removeFromPlaylist?: () => void;
}

const $details = signal<Track | null>(null);
const $adding = signal<Track[] | null>(null);

export function openAddToPlaylist(tracks: Track[]) {
    $adding.value = tracks;
}

export function trackMenu(track: Track, { removeFromQueue, removeFromPlaylist }: TrackMenuContext = {}): MenuEntry[] {
    const liked = isLiked(track);
    const entries: (MenuEntry | false | undefined)[] = [
        track.available && { label: t('track.play_next'), icon: PlaylistPlayIcon, onClick: () => playNext([track]) },
        track.available && {
            label: t('track.add_queue'),
            icon: PlaylistMusicIcon,
            onClick: () => addToQueue([track]),
        },
        removeFromQueue && { label: t('track.remove_queue'), icon: CloseIcon, onClick: removeFromQueue },
        'divider',
        { label: t('track.go_album'), icon: AlbumIcon, href: `/albums/${track.albumId}` },
        ...track.artists.map((artist) => ({
            label: track.artists.length > 1 ? t('track.go_to', artist.name) : t('track.go_artist'),
            icon: ArtistIcon,
            href: `/artists/${artist.id}`,
        })),
        'divider',
        {
            label: t(liked ? 'like.remove' : 'like.add'),
            icon: liked ? HeartIcon : HeartOutlineIcon,
            onClick: () => void toggleLike('track', track),
        },
        { label: t('track.add_playlist'), icon: PlaylistPlusIcon, onClick: () => openAddToPlaylist([track]) },
        removeFromPlaylist && {
            label: t('track.remove_playlist'),
            icon: PlaylistRemoveIcon,
            onClick: removeFromPlaylist,
        },
        'divider',
        { label: t('track.details'), icon: InfoIcon, onClick: () => ($details.value = track) },
        // The files of the desktop app are already in the music folder
        !isDesktop() &&
            track.available && {
                label: t('track.download'),
                icon: DownloadIcon,
                onClick: () => void downloadTrack(track),
            },
    ];
    return entries.filter((entry, index) => !!entry && (entry !== 'divider' || index > 0)) as MenuEntry[];
}

// Shows the dialogs that the menu opens, must be rendered once
export function TrackDialogs() {
    return (
        <>
            {$details.value && <TrackDialog track={$details.value} onClose={() => ($details.value = null)} />}
            {$adding.value && <AddToPlaylistDialog tracks={$adding.value} onClose={() => ($adding.value = null)} />}
        </>
    );
}
