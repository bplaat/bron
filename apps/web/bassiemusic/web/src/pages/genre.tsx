/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { useMemo } from 'preact/hooks';
import { type Album, type Genre } from '../../src-gen/api.ts';
import { CardList } from '../components/card-list.tsx';
import { AlbumCard } from '../components/cards.tsx';
import { AlbumIcon } from '../components/icons.tsx';
import { DetailHeader } from '../components/page-header.tsx';
import { PagedTrackList } from '../components/paged-track-list.tsx';
import { PlayButtons } from '../components/play-buttons.tsx';
import { Loading, LoadError } from '../components/states.tsx';
import { Tabs } from '../components/tabs.tsx';
import { useFetch } from '../hooks/use-fetch.ts';
import { useInfiniteList } from '../hooks/use-infinite-list.ts';
import { usePageTitle } from '../navigation.ts';
import { t, tn } from '../services/i18n.service.ts';
import { collectTracks } from '../services/library.service.ts';

export function GenrePage({ params: { id, tab } }: { params: { id: string; tab?: string } }) {
    const { data: genre, error, reload } = useFetch<Genre>(`/api/genres/${id}`);
    const filter = useMemo(() => ({ genre_id: id }), [id]);
    usePageTitle(genre?.name ?? t('nav.genres'));
    if (error !== undefined) return <LoadError error={error} onRetry={reload} />;
    if (!genre) return <Loading />;

    const header = (
        <>
            <DetailHeader
                back="/genres"
                title={genre.name}
                buttons={<PlayButtons getTracks={() => collectTracks(filter)} />}
            >
                <p class="has-text-weak">
                    {tn('count.albums', genre.albumCount)} {'\u00b7'} {tn('count.tracks', genre.trackCount)}
                </p>
            </DetailHeader>
            <Tabs
                label={genre.name}
                tabs={{ [`/genres/${id}`]: t('nav.albums'), [`/genres/${id}/tracks`]: t('nav.tracks') }}
            />
        </>
    );
    return tab === 'tracks' ? (
        <PagedTrackList label={genre.name} empty={t('tracks.empty')} filter={filter} header={() => header} />
    ) : (
        <>
            {header}
            <GenreAlbums id={id} />
        </>
    );
}

function GenreAlbums({ id }: { id: string }) {
    const list = useInfiniteList<Album>(`/api/albums?genre_id=${id}&limit=50`);
    return <CardList list={list} card={AlbumCard} icon={AlbumIcon} empty={t('albums.empty')} />;
}
