/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { type Album, type AlbumKind, type ArtistResponse } from '../../src-gen/api.ts';
import { LikeButton, PinButton } from '../components/buttons.tsx';
import { AlbumCard, CardGrid } from '../components/cards.tsx';
import { Cover } from '../components/cover.tsx';
import { DetailHeader } from '../components/page-header.tsx';
import { PlayButtons } from '../components/play-buttons.tsx';
import { SimpleTrackList } from '../components/simple-track-list.tsx';
import { Loading, LoadError } from '../components/states.tsx';
import { useFetch } from '../hooks/use-fetch.ts';
import { usePageTitle } from '../navigation.ts';
import { t, tn } from '../services/i18n.service.ts';
import { collectTracks } from '../services/library.service.ts';

const MAX_TOP_TRACKS = 5;

export function ArtistPage({ params: { id } }: { params: { id: string } }) {
    const { data, error, reload } = useFetch<ArtistResponse>(`/api/artists/${id}`);
    usePageTitle(data?.artist.name ?? t('nav.artists'));
    if (error !== undefined) return <LoadError error={error} onRetry={reload} />;
    if (!data) return <Loading />;

    const { artist, albums, appearsOn, topTracks } = data;
    const ofKind = (...kinds: AlbumKind[]) => albums.filter((album) => kinds.includes(album.kind));
    return (
        <>
            <DetailHeader
                back="/artists"
                image={
                    <Cover
                        key={artist.id}
                        coverId={artist.coverId}
                        size={512}
                        fallback="artist"
                        eager
                        class="is-round"
                    />
                }
                title={artist.name}
                buttons={
                    <>
                        <PlayButtons getTracks={() => collectTracks({ artist_id: artist.id })} />
                        <LikeButton itemType="artist" item={artist} class="is-large" />
                        <PinButton itemType="artist" item={artist} />
                    </>
                }
            >
                <p class="has-text-weak">
                    {tn('count.albums', artist.albumCount)} {'\u00b7'} {tn('count.tracks', artist.trackCount)}
                </p>
            </DetailHeader>
            {topTracks.length > 0 && (
                <section>
                    <h2 class="title is-4">{t('artist.top_tracks')}</h2>
                    <SimpleTrackList label={t('artist.top_tracks')} tracks={topTracks.slice(0, MAX_TOP_TRACKS)} />
                </section>
            )}
            <AlbumSection title={t('nav.albums')} albums={ofKind('album')} />
            <AlbumSection title={t('artist.singles')} albums={ofKind('ep', 'single')} />
            <AlbumSection title={t('artist.appears_on')} albums={appearsOn} />
        </>
    );
}

function AlbumSection({ title, albums }: { title: string; albums: Album[] }) {
    if (albums.length === 0) return null;
    return (
        <section>
            <h2 class="title is-4">{title}</h2>
            <CardGrid>
                {albums.map((album) => (
                    <AlbumCard key={album.id} item={album} />
                ))}
            </CardGrid>
        </section>
    );
}
