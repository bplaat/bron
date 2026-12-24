/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { useState } from 'preact/hooks';
import { type Playlist, type PlaylistResponse, type Track } from '../../src-gen/api.ts';
import { LikeButton, PinButton } from '../components/buttons.tsx';
import { CoverCollage } from '../components/cover.tsx';
import { ConfirmDialog } from '../components/dialog.tsx';
import { DeleteIcon, EarthIcon, MusicNoteIcon, PencilIcon } from '../components/icons.tsx';
import { type MenuEntry } from '../components/menu.tsx';
import { DetailHeader } from '../components/page-header.tsx';
import { PlayButtons } from '../components/play-buttons.tsx';
import { PlaylistDialog } from '../components/playlist-dialog.tsx';
import { SimpleTrackList } from '../components/simple-track-list.tsx';
import { Empty, Loading, LoadError } from '../components/states.tsx';
import { useFetch } from '../hooks/use-fetch.ts';
import { navigate, usePageTitle } from '../navigation.ts';
import { formatLongDuration, t, tn } from '../services/i18n.service.ts';
import { deletePlaylist, savePlaylist } from '../services/playlists.service.ts';
import { $authUser } from '../services/session.service.ts';
import { showToast } from '../services/toast.service.ts';
import { moved } from '../utils.ts';

export function PlaylistPage({ params: { id } }: { params: { id: string } }) {
    const { data, error, reload, setData } = useFetch<PlaylistResponse>(`/api/playlists/${id}`);
    const [dialog, setDialog] = useState<'edit' | 'delete' | null>(null);
    usePageTitle(data?.playlist.name ?? t('nav.playlists'));
    if (error !== undefined) return <LoadError error={error} onRetry={reload} />;
    if (!data) return <Loading />;

    const { playlist, tracks } = data;
    const isOwner = playlist.userId === $authUser.value!.id;
    const setPlaylist = (playlist: Playlist) => setData({ playlist, tracks });

    // Shows the change directly, and goes back to the tracks on the server when it can not be saved
    async function saveTracks(tracks: Track[]) {
        setData({ playlist, tracks });
        const { name, public: isPublic } = playlist;
        const trackIds = tracks.map((track) => track.id);
        const { data } = await savePlaylist(id, { name, public: isPublic, trackIds });
        if (data) {
            setData({ playlist: data, tracks });
        } else {
            showToast(t('app.save_error'), { error: true });
            reload();
        }
    }

    const entries: MenuEntry[] = isOwner
        ? [
              'divider',
              { label: t('playlist.edit'), icon: PencilIcon, onClick: () => setDialog('edit') },
              { label: t('playlist.delete'), icon: DeleteIcon, onClick: () => setDialog('delete') },
          ]
        : [];

    return (
        <>
            <DetailHeader
                back="/playlists"
                image={<CoverCollage coverIds={playlist.coverIds} eager />}
                title={playlist.name}
                buttons={
                    <>
                        <PlayButtons getTracks={() => tracks} entries={entries} />
                        <LikeButton itemType="playlist" item={playlist} class="is-large" />
                        <PinButton itemType="playlist" item={playlist} />
                    </>
                }
            >
                <p>{t('playlist.by', playlist.userName)}</p>
                {playlist.public && (
                    <p class="tags">
                        <span class="tag">
                            <EarthIcon class="is-tiny" />
                            {t('playlist.public')}
                        </span>
                    </p>
                )}
                <p class="has-text-weak">
                    {tn('count.tracks', playlist.trackCount)}
                    {playlist.trackCount > 0 && ` \u00b7 ${formatLongDuration(playlist.durationMs)}`}
                </p>
            </DetailHeader>
            {tracks.length > 0 ? (
                <SimpleTrackList
                    label={playlist.name}
                    tracks={tracks}
                    onMove={isOwner ? (from, to) => void saveTracks(moved(tracks, from, to)) : undefined}
                    menuContext={(index) =>
                        isOwner
                            ? { removeFromPlaylist: () => void saveTracks(tracks.filter((_, i) => i !== index)) }
                            : {}
                    }
                />
            ) : (
                <Empty icon={MusicNoteIcon} title={t('playlist.empty')}>
                    {isOwner && <p>{t('playlist.empty_help')}</p>}
                </Empty>
            )}

            {dialog === 'edit' && (
                <PlaylistDialog playlist={playlist} onSaved={setPlaylist} onClose={() => setDialog(null)} />
            )}
            {dialog === 'delete' && (
                <ConfirmDialog
                    title={t('playlist.delete')}
                    message={t('playlist.delete_confirm', playlist.name)}
                    confirmLabel={t('app.delete')}
                    onConfirm={async () => {
                        if (await deletePlaylist(id)) navigate('/playlists', { replace: true });
                    }}
                    onClose={() => setDialog(null)}
                />
            )}
        </>
    );
}
