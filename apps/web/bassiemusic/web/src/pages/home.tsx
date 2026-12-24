/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { type HomeResponse } from '../../src-gen/api.ts';
import { AlbumCard, ArtistCard, CardGrid } from '../components/cards.tsx';
import { MusicNoteIcon } from '../components/icons.tsx';
import { PageHeader } from '../components/page-header.tsx';
import { SimpleTrackList } from '../components/simple-track-list.tsx';
import { Empty, Loading, LoadError } from '../components/states.tsx';
import { useFetch } from '../hooks/use-fetch.ts';
import { usePageTitle } from '../navigation.ts';
import { t } from '../services/i18n.service.ts';
import { $authUser, isDesktop } from '../services/session.service.ts';
import { cx } from '../utils.ts';

const MAX_TRACKS = 10;

export function HomePage() {
    usePageTitle(t('nav.home'));
    const { data, error, reload } = useFetch<HomeResponse>('/api/home');
    return (
        <>
            <PageHeader title={t('nav.home')} />
            {error !== undefined ? (
                <LoadError error={error} onRetry={reload} />
            ) : data ? (
                <HomeLists {...data} />
            ) : (
                <Loading />
            )}
        </>
    );
}

function HomeLists({ recentlyAddedAlbums, recentlyPlayedAlbums, mostPlayedArtists, mostPlayedTracks }: HomeResponse) {
    if (recentlyAddedAlbums.length === 0) {
        const isAdmin = $authUser.value!.role === 'admin';
        return (
            <Empty icon={MusicNoteIcon} title={t('home.empty')}>
                <p>{t(isDesktop() ? 'home.empty_desktop' : isAdmin ? 'home.empty_admin' : 'home.empty_user')}</p>
                {(isDesktop() || isAdmin) && (
                    <a class="button is-link" href={isDesktop() ? '/settings' : '/admin/library'}>
                        {t(isDesktop() ? 'nav.settings' : 'nav.library')}
                    </a>
                )}
            </Empty>
        );
    }
    return (
        <>
            <AlbumRow title={t('home.recently_played')} albums={recentlyPlayedAlbums} class="is-large" />
            <AlbumRow title={t('home.recently_added')} albums={recentlyAddedAlbums} />
            {mostPlayedArtists.length > 0 && (
                <section>
                    <h2 class="title is-4">{t('home.top_artists')}</h2>
                    <CardGrid class="is-row">
                        {mostPlayedArtists.map((artist) => (
                            <ArtistCard key={artist.id} item={artist} />
                        ))}
                    </CardGrid>
                </section>
            )}
            {mostPlayedTracks.length > 0 && (
                <section>
                    <h2 class="title is-4">{t('home.top_tracks')}</h2>
                    <SimpleTrackList label={t('home.top_tracks')} tracks={mostPlayedTracks.slice(0, MAX_TRACKS)} />
                </section>
            )}
        </>
    );
}

interface AlbumRowProps {
    title: string;
    albums: HomeResponse['recentlyAddedAlbums'];
    class?: string;
}

function AlbumRow({ title, albums, class: className }: AlbumRowProps) {
    if (albums.length === 0) return null;
    return (
        <section>
            <h2 class="title is-4">{title}</h2>
            <CardGrid class={cx('is-row', className)}>
                {albums.map((album) => (
                    <AlbumCard key={album.id} item={album} />
                ))}
            </CardGrid>
        </section>
    );
}
