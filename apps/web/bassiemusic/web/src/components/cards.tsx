/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { type ComponentChildren } from 'preact';
import {
    type Album,
    type AlbumResponse,
    type Artist,
    type Genre,
    type Playlist,
    type PlaylistResponse,
    type Track,
} from '../../src-gen/api.ts';
import { getJson } from '../services/api.service.ts';
import { isPinned } from '../services/desktop.service.ts';
import { t, tn } from '../services/i18n.service.ts';
import { collectTracks } from '../services/library.service.ts';
import { playTracks } from '../services/player.service.ts';
import { $authUser, isDesktop } from '../services/session.service.ts';
import { showToast } from '../services/toast.service.ts';
import { cx } from '../utils.ts';
import { ArtistLinks } from './artist-links.tsx';
import { IconButton } from './buttons.tsx';
import { Cover, CoverCollage } from './cover.tsx';
import { EarthIcon, GenreIcon, OfflineIcon, PlayIcon } from './icons.tsx';

const albumTracks = async (id: string) => (await getJson<AlbumResponse>(`/api/albums/${id}`)).tracks;
const playlistTracks = async (id: string) => (await getJson<PlaylistResponse>(`/api/playlists/${id}`)).tracks;

interface CardProps {
    href: string;
    title: string;
    image: ComponentChildren;
    tags?: ComponentChildren;
    getTracks?: () => Promise<Track[]>;
    class?: string;
    children?: ComponentChildren;
}

// The link of the title covers the whole card, the other buttons and links are above it
function Card({ href, title, image, tags, getTracks, class: className, children }: CardProps) {
    async function play() {
        const tracks = await getTracks!().catch(() => null);
        if (tracks) void playTracks(tracks);
        else showToast(t('app.load_error'), { error: true });
    }

    return (
        <article class={cx('card', className)}>
            <div class="card-image">
                {image}
                {tags && <div class="card-tags">{tags}</div>}
                {getTracks && (
                    <IconButton icon={PlayIcon} label={t('player.play_item', title)} class="card-play" onClick={play} />
                )}
            </div>
            <div class="card-content">
                <h3 class="title is-6">
                    <a class="card-link" href={href} title={title}>
                        {title}
                    </a>
                </h3>
                {children && <p class="card-subtitle">{children}</p>}
            </div>
        </article>
    );
}

export function CardGrid({ children, class: className }: { children: ComponentChildren; class?: string }) {
    return <div class={cx('card-grid', className)}>{children}</div>;
}

const pinnedTag = (item: { id: string; pinned?: boolean }) =>
    isDesktop() &&
    isPinned(item) && (
        <span class="tag" title={t('offline.kept')}>
            <OfflineIcon class="is-tiny" />
        </span>
    );

export function ExplicitTag() {
    return (
        <span class="tag is-danger is-explicit" title={t('track.explicit')}>
            E
        </span>
    );
}

// A track or album that is only known from Deezer or Spotify, without a file yet
export function CatalogTag() {
    return (
        <span class="tag is-catalog" title={t('catalog.help')}>
            {t('catalog.tag')}
        </span>
    );
}

export function AlbumCard({ item: album }: { item: Album }) {
    const isCatalog = album.trackCount > 0 && album.catalogTrackCount === album.trackCount;
    return (
        <Card
            href={`/albums/${album.id}`}
            title={album.title}
            image={<Cover coverId={album.coverId} size={512} />}
            tags={isCatalog ? <CatalogTag /> : pinnedTag(album)}
            getTracks={isCatalog ? undefined : () => albumTracks(album.id)}
            class={isCatalog ? 'is-catalog' : undefined}
        >
            {album.explicit && <ExplicitTag />}
            <ArtistLinks artists={album.artists} fallback={album.artist} />
            {album.kind !== 'album' && ` \u00b7 ${t(`album.kind.${album.kind}`)}`}
        </Card>
    );
}

export function ArtistCard({ item: artist }: { item: Artist }) {
    return (
        <Card
            href={`/artists/${artist.id}`}
            title={artist.name}
            image={<Cover coverId={artist.coverId} size={512} fallback="artist" />}
            tags={pinnedTag(artist)}
            getTracks={() => collectTracks({ artist_id: artist.id })}
            class="is-artist"
        >
            {artist.albumCount > 0 ? tn('count.albums', artist.albumCount) : tn('count.tracks', artist.trackCount)}
        </Card>
    );
}

export function PlaylistCard({ item: playlist }: { item: Playlist }) {
    return (
        <Card
            href={`/playlists/${playlist.id}`}
            title={playlist.name}
            image={<CoverCollage coverIds={playlist.coverIds} />}
            tags={
                <>
                    {pinnedTag(playlist)}
                    {playlist.public && (
                        <span class="tag" title={t('playlist.public')}>
                            <EarthIcon class="is-tiny" />
                        </span>
                    )}
                </>
            }
            getTracks={() => playlistTracks(playlist.id)}
        >
            {playlist.userId === $authUser.value!.id ? tn('count.tracks', playlist.trackCount) : playlist.userName}
        </Card>
    );
}

export function GenreCard({ item: genre }: { item: Genre }) {
    return (
        <a class="box genre-card" href={`/genres/${genre.id}`}>
            <GenreIcon />
            <span>
                <strong>{genre.name}</strong>
                <span>{tn('count.albums', genre.albumCount)}</span>
            </span>
        </a>
    );
}
