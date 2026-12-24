/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { type ComponentType } from 'preact';
import { useEffect, useState } from 'preact/hooks';
import { useSearch } from 'wouter-preact';
import { type SearchResponse } from '../../src-gen/api.ts';
import { AlbumCard, ArtistCard, CardGrid, GenreCard, PlaylistCard } from '../components/cards.tsx';
import { SearchIcon } from '../components/icons.tsx';
import { PageHeader } from '../components/page-header.tsx';
import { SimpleTrackList } from '../components/simple-track-list.tsx';
import { Empty, Loading, LoadError } from '../components/states.tsx';
import { useFetch } from '../hooks/use-fetch.ts';
import { navigate, usePageTitle } from '../navigation.ts';
import { withQuery } from '../services/api.service.ts';
import { t, type TranslationKey } from '../services/i18n.service.ts';
import { cx } from '../utils.ts';

const DEBOUNCE = 200;

export function SearchPage() {
    usePageTitle(t('nav.search'));
    const query = new URLSearchParams(useSearch()).get('q') ?? '';
    const [value, setValue] = useState(query);
    const { data, error, loading, reload } = useFetch<SearchResponse>(
        query ? withQuery('/api/search', { q: query }) : null,
        { keep: true },
    );

    useEffect(() => setValue((value) => (value.trim() === query ? value : query)), [query]);

    useEffect(() => {
        if (value.trim() === query) return;
        const timeout = setTimeout(
            () => navigate(withQuery('/search', { q: value.trim() }), { replace: true }),
            DEBOUNCE,
        );
        return () => clearTimeout(timeout);
    }, [value]);

    return (
        <>
            <PageHeader title={t('nav.search')} />
            <div class={cx('control has-icons-left search-field', query && loading && 'is-loading')} role="search">
                <input
                    class="input is-medium"
                    id="search"
                    type="search"
                    autofocus
                    autocomplete="off"
                    enterkeyhint="search"
                    placeholder={t('search.placeholder')}
                    aria-label={t('search.placeholder')}
                    value={value}
                    onInput={(event) => setValue(event.currentTarget.value)}
                />
                <span class="icon is-left">
                    <SearchIcon />
                </span>
            </div>
            {query === '' ? (
                <Empty icon={SearchIcon} title={t('search.start')} />
            ) : error !== undefined ? (
                <LoadError error={error} onRetry={reload} />
            ) : data ? (
                <SearchResults query={query} {...data} />
            ) : (
                <Loading />
            )}
        </>
    );
}

function SearchResults({ query, artists, albums, tracks, playlists, genres }: SearchResponse & { query: string }) {
    if (artists.length + albums.length + tracks.length + playlists.length + genres.length === 0) {
        return <Empty icon={SearchIcon} title={t('search.empty', query)} />;
    }
    return (
        <>
            <ResultRow type="artists" items={artists} query={query} card={ArtistCard} />
            <ResultRow type="albums" items={albums} query={query} card={AlbumCard} />
            {tracks.length > 0 && (
                <section>
                    <ResultTitle type="tracks" query={query} />
                    <SimpleTrackList label={t('nav.tracks')} tracks={tracks} />
                </section>
            )}
            <ResultRow type="playlists" items={playlists} query={query} card={PlaylistCard} />
            <ResultRow type="genres" items={genres} query={query} card={GenreCard} />
        </>
    );
}

type ResultType = keyof SearchResponse;

function ResultTitle({ type, query }: { type: ResultType; query: string }) {
    return (
        <div class="section-title">
            <h2 class="title is-4">{t(`nav.${type}` satisfies TranslationKey)}</h2>
            <a href={withQuery(`/${type}`, { q: query })}>{t('search.show_all')}</a>
        </div>
    );
}

interface ResultRowProps<T> {
    type: ResultType;
    items: T[];
    query: string;
    card: ComponentType<{ item: T }>;
}

function ResultRow<T extends { id: string }>({ type, items, query, card: Card }: ResultRowProps<T>) {
    if (items.length === 0) return null;
    return (
        <section>
            <ResultTitle type={type} query={query} />
            <CardGrid class={type === 'genres' ? 'is-wide' : 'is-row'}>
                {items.map((item) => (
                    <Card key={item.id} item={item} />
                ))}
            </CardGrid>
        </section>
    );
}
