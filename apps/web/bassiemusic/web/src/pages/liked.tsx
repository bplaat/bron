/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { type ComponentChildren } from 'preact';
import { Redirect } from 'wouter-preact';
import { type Album, type Artist, type Playlist } from '../../src-gen/api.ts';
import { CardList } from '../components/card-list.tsx';
import { AlbumCard, ArtistCard, PlaylistCard } from '../components/cards.tsx';
import { HeartOutlineIcon } from '../components/icons.tsx';
import { PageHeader } from '../components/page-header.tsx';
import { PagedTrackList } from '../components/paged-track-list.tsx';
import { Tabs } from '../components/tabs.tsx';
import { useInfiniteList } from '../hooks/use-infinite-list.ts';
import { usePageTitle } from '../navigation.ts';
import { t } from '../services/i18n.service.ts';

const CARDS = { artists: ArtistCard, albums: AlbumCard, playlists: PlaylistCard };
const TRACKS_FILTER = { liked: true };
const TAB_KEY = 'liked-tab';

export function LikedPage({ params: { tab } }: { params: { tab?: string } }) {
    usePageTitle(t('nav.liked'));
    if (tab !== 'tracks' && !(tab && tab in CARDS)) {
        return <Redirect to={`/liked/${localStorage.getItem(TAB_KEY) ?? 'tracks'}`} replace />;
    }
    localStorage.setItem(TAB_KEY, tab);
    return tab === 'tracks' ? (
        <PagedTrackList
            label={t('nav.liked')}
            empty={t('liked.empty')}
            filter={TRACKS_FILTER}
            header={(_, buttons) => <LikedHeader>{buttons}</LikedHeader>}
        />
    ) : (
        <LikedCards key={tab} type={tab as keyof typeof CARDS} />
    );
}

function LikedHeader({ children }: { children?: ComponentChildren }) {
    return (
        <>
            <PageHeader title={t('nav.liked')}>{children}</PageHeader>
            <Tabs
                label={t('nav.liked')}
                tabs={{
                    '/liked/tracks': t('nav.tracks'),
                    '/liked/albums': t('nav.albums'),
                    '/liked/artists': t('nav.artists'),
                    '/liked/playlists': t('nav.playlists'),
                }}
            />
        </>
    );
}

function LikedCards({ type }: { type: keyof typeof CARDS }) {
    // Also shows liked artists that have no albums of their own
    const filter = type === 'artists' ? '&album_artists=false' : '';
    const list = useInfiniteList<Artist & Album & Playlist>(`/api/${type}?liked=true&limit=50${filter}`);
    return (
        <>
            <LikedHeader />
            <CardList list={list} card={CARDS[type]} icon={HeartOutlineIcon} empty={t('liked.empty')} />
        </>
    );
}
