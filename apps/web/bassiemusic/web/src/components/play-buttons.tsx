/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { type Track } from '../../src-gen/api.ts';
import { t } from '../services/i18n.service.ts';
import { addToQueue, playShuffled, playTracks } from '../services/player.service.ts';
import { showToast } from '../services/toast.service.ts';
import { IconButton } from './buttons.tsx';
import { DotsIcon, PlaylistMusicIcon, PlaylistPlusIcon, PlayIcon, ShuffleIcon } from './icons.tsx';
import { type MenuEntry, openMenu } from './menu.tsx';
import { openAddToPlaylist } from './track-menu.tsx';

interface PlayButtonsProps {
    getTracks: () => Track[] | Promise<Track[]>;
    // More items for the menu
    entries?: MenuEntry[];
}

// The buttons that do something with all the tracks of an album, artist, genre or playlist
export function PlayButtons({ getTracks, entries = [] }: PlayButtonsProps) {
    async function run(action: (tracks: Track[]) => unknown) {
        try {
            await action(await getTracks());
        } catch {
            showToast(t('app.load_error'), { error: true });
        }
    }

    return (
        <>
            <IconButton
                icon={PlayIcon}
                label={t('player.play')}
                class="is-link is-large"
                onClick={() => void run((tracks) => playTracks(tracks))}
            >
                <span>{t('player.play')}</span>
            </IconButton>
            <IconButton
                icon={ShuffleIcon}
                label={t('player.shuffle')}
                class="is-large"
                onClick={() => void run(playShuffled)}
            />
            <IconButton
                icon={DotsIcon}
                label={t('app.more')}
                class="is-large is-last"
                aria-haspopup="menu"
                onClick={(event) =>
                    openMenu(event, t('app.more'), [
                        {
                            label: t('track.add_queue'),
                            icon: PlaylistMusicIcon,
                            onClick: () => void run(addToQueue),
                        },
                        {
                            label: t('track.add_playlist'),
                            icon: PlaylistPlusIcon,
                            onClick: () => void run(openAddToPlaylist),
                        },
                        ...entries,
                    ])
                }
            />
        </>
    );
}
