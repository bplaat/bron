/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { type ComponentChildren, type ComponentType } from 'preact';
import { useMemo, useState } from 'preact/hooks';
import { useSearch } from 'wouter-preact';
import { type Album, type Artist, type Genre, type Playlist } from '../../src-gen/api.ts';
import { CardList } from '../components/card-list.tsx';
import { AlbumCard, ArtistCard, GenreCard, PlaylistCard } from '../components/cards.tsx';
import {
    AlbumIcon,
    type AlertIcon,
    ArtistIcon,
    GenreIcon,
    PlaylistMusicIcon,
    PlaylistPlusIcon,
} from '../components/icons.tsx';
import { PageHeader, SortButton, useSort } from '../components/page-header.tsx';
import { PagedTrackList } from '../components/paged-track-list.tsx';
import { PlaylistDialog } from '../components/playlist-dialog.tsx';
import { useInfiniteList } from '../hooks/use-infinite-list.ts';
import { navigate, usePageTitle } from '../navigation.ts';
import { withQuery } from '../services/api.service.ts';
import { formatNumber, t, tn } from '../services/i18n.service.ts';

const useQuery = () => new URLSearchParams(useSearch()).get('q');

// Shown when the page is opened from the search page
function QueryTag({ query }: { query: string | null }) {
    if (!query) return null;
    return (
        <span class="tag is-medium">
            {t('search.query', query)}
            <button
                class="delete is-small"
                type="button"
                aria-label={t('search.clear')}
                onClick={() => navigate(window.location.pathname)}
            />
        </span>
    );
}

interface CardPageProps<T> {
    path: string;
    title: string;
    empty: string;
    icon: typeof AlertIcon;
    card: ComponentType<{ item: T }>;
    sort?: string;
    limit?: number;
    children?: ComponentChildren;
}

function CardPage<T extends { id: string }>(props: CardPageProps<T>) {
    const { path, title, empty, icon, card, sort, limit = 50, children } = props;
    usePageTitle(title);
    const query = useQuery();
    const list = useInfiniteList<T>(withQuery(path, { q: query, sort, limit }));
    return (
        <>
            <PageHeader title={title} count={list.total === undefined ? undefined : formatNumber(list.total)}>
                <QueryTag query={query} />
                {children}
            </PageHeader>
            <CardList list={list} card={card} icon={icon} empty={query ? t('search.empty', query) : empty} />
        </>
    );
}

export function ArtistsPage() {
    const options = {
        name: t('sort.name'),
        name_desc: t('sort.name_desc'),
        created_at_desc: t('sort.created_at_desc'),
        created_at: t('sort.created_at'),
    };
    const [sort, setSort] = useSort(options);
    return (
        <CardPage<Artist>
            path="/api/artists"
            title={t('nav.artists')}
            empty={t('artists.empty')}
            icon={ArtistIcon}
            card={ArtistCard}
            sort={sort}
        >
            <SortButton options={options} sort={sort} onSort={setSort} />
        </CardPage>
    );
}

export function AlbumsPage() {
    const options = {
        title: t('sort.name'),
        title_desc: t('sort.name_desc'),
        artist: t('sort.artist'),
        artist_desc: t('sort.artist_desc'),
        date_desc: t('sort.date_desc'),
        date: t('sort.date'),
        created_at_desc: t('sort.created_at_desc'),
        created_at: t('sort.created_at'),
    };
    const [sort, setSort] = useSort(options);
    return (
        <CardPage<Album>
            path="/api/albums"
            title={t('nav.albums')}
            empty={t('albums.empty')}
            icon={AlbumIcon}
            card={AlbumCard}
            sort={sort}
        >
            <SortButton options={options} sort={sort} onSort={setSort} />
        </CardPage>
    );
}

export function GenresPage() {
    return (
        <CardPage<Genre>
            path="/api/genres"
            title={t('nav.genres')}
            empty={t('genres.empty')}
            icon={GenreIcon}
            card={GenreCard}
            limit={100}
        />
    );
}

export function PlaylistsPage() {
    const [creating, setCreating] = useState(false);
    return (
        <CardPage<Playlist>
            path="/api/playlists"
            title={t('nav.playlists')}
            empty={t('playlists.empty')}
            icon={PlaylistMusicIcon}
            card={PlaylistCard}
        >
            <button class="button" type="button" onClick={() => setCreating(true)}>
                <PlaylistPlusIcon />
                <span>{t('playlist.create')}</span>
            </button>
            {creating && <PlaylistDialog onClose={() => setCreating(false)} />}
        </CardPage>
    );
}

export function TracksPage() {
    usePageTitle(t('nav.tracks'));
    const options = {
        artist: t('sort.artist'),
        artist_desc: t('sort.artist_desc'),
        title: t('sort.name'),
        title_desc: t('sort.name_desc'),
        plays_desc: t('sort.plays_desc'),
        plays: t('sort.plays'),
        created_at_desc: t('sort.created_at_desc'),
        created_at: t('sort.created_at'),
    };
    const [sort, setSort] = useSort(options);
    const query = useQuery();
    const filter = useMemo(() => ({ q: query ?? undefined, sort }), [query, sort]);
    return (
        <PagedTrackList
            label={t('nav.tracks')}
            empty={query ? t('search.empty', query) : t('tracks.empty')}
            filter={filter}
            header={(total, buttons) => (
                <PageHeader title={t('nav.tracks')} count={total === undefined ? undefined : tn('count.tracks', total)}>
                    <QueryTag query={query} />
                    {buttons}
                    <SortButton options={options} sort={sort} onSort={setSort} />
                </PageHeader>
            )}
        />
    );
}
