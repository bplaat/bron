/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { CloseIcon, PlaylistMusicIcon, PlaylistPlusIcon } from '../components/icons.tsx';
import { PageHeader } from '../components/page-header.tsx';
import { Empty } from '../components/states.tsx';
import { TrackList } from '../components/track-list.tsx';
import { openAddToPlaylist } from '../components/track-menu.tsx';
import { usePageTitle } from '../navigation.ts';
import { t, tn } from '../services/i18n.service.ts';
import {
    $position,
    $queue,
    clearQueue,
    jumpTo,
    moveInQueue,
    removeFromQueue,
    togglePlay,
} from '../services/player.service.ts';

export function QueuePage() {
    usePageTitle(t('nav.queue'));
    const queue = $queue.value;
    const position = $position.value;
    return (
        <>
            <PageHeader title={t('nav.queue')} count={queue.length > 0 ? tn('count.tracks', queue.length) : undefined}>
                <button
                    class="button"
                    type="button"
                    disabled={queue.length === 0}
                    onClick={() => openAddToPlaylist(queue.map(({ track }) => track))}
                >
                    <PlaylistPlusIcon />
                    <span>{t('track.add_playlist')}</span>
                </button>
                <button class="button" type="button" disabled={queue.length === 0} onClick={clearQueue}>
                    <CloseIcon />
                    <span>{t('queue.clear')}</span>
                </button>
            </PageHeader>
            {queue.length === 0 ? (
                <Empty icon={PlaylistMusicIcon} title={t('queue.empty')} />
            ) : (
                <TrackList
                    label={t('nav.queue')}
                    count={queue.length}
                    row={(index) => queue[index]}
                    isCurrent={(index) => index === position}
                    onPlay={(index) => (index === position ? togglePlay() : jumpTo(index))}
                    onMove={moveInQueue}
                    menuContext={(index) => ({ removeFromQueue: () => removeFromQueue(index) })}
                />
            )}
        </>
    );
}
