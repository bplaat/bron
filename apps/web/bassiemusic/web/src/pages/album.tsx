/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { type AlbumResponse } from '../../src-gen/api.ts';
import { ArtistLinks } from '../components/artist-links.tsx';
import { LikeButton, PinButton } from '../components/buttons.tsx';
import { CatalogTag, ExplicitTag } from '../components/cards.tsx';
import { Cover } from '../components/cover.tsx';
import { DetailHeader } from '../components/page-header.tsx';
import { PlayButtons } from '../components/play-buttons.tsx';
import { SimpleTrackList } from '../components/simple-track-list.tsx';
import { Loading, LoadError } from '../components/states.tsx';
import { useFetch } from '../hooks/use-fetch.ts';
import { usePageTitle } from '../navigation.ts';
import { formatLongDuration, formatNumber, formatReleaseDate, t, tn } from '../services/i18n.service.ts';
import { $playing, $track } from '../services/player.service.ts';
import { cx } from '../utils.ts';

export function AlbumPage({ params: { id } }: { params: { id: string } }) {
    const { data, error, reload } = useFetch<AlbumResponse>(`/api/albums/${id}`);
    usePageTitle(data?.album.title ?? t('nav.albums'));
    if (error !== undefined) return <LoadError error={error} onRetry={reload} />;
    if (!data) return <Loading />;

    const { album, genres, label, copyright, tracks } = data;
    return (
        <>
            <DetailHeader
                back="/albums"
                image={
                    <div class={cx('sleeve', $playing.value && $track.value?.albumId === album.id && 'is-playing')}>
                        <span class="record" />
                        <Cover
                            key={album.id}
                            coverId={album.coverId}
                            size={512}
                            eager
                            alt={t('album.cover', album.title)}
                        />
                    </div>
                }
                title={album.title}
                buttons={
                    <>
                        <PlayButtons getTracks={() => tracks} />
                        <LikeButton itemType="album" item={album} class="is-large" />
                        <PinButton itemType="album" item={album} />
                    </>
                }
            >
                <p class="detail-links">
                    <ArtistLinks artists={album.artists} fallback={album.artist} />
                </p>
                <p class="tags">
                    <span class="tag">{t(`album.kind.${album.kind}`)}</span>
                    {album.compilation && <span class="tag">{t('details.compilation')}</span>}
                    {album.explicit && <ExplicitTag />}
                    {album.catalogTrackCount === album.trackCount && <CatalogTag />}
                    {genres.map((genre) => (
                        <a key={genre.id} class="tag" href={`/genres/${genre.id}`}>
                            {genre.name}
                        </a>
                    ))}
                </p>
                <p class="has-text-weak">
                    {[
                        album.date ? formatReleaseDate(album.date) : album.year,
                        album.catalogTrackCount > 0
                            ? t(
                                  'album.in_library',
                                  formatNumber(album.trackCount - album.catalogTrackCount),
                                  formatNumber(album.trackCount),
                              )
                            : tn('count.tracks', album.trackCount),
                        formatLongDuration(album.durationMs),
                    ]
                        .filter(Boolean)
                        .join(' \u00b7 ')}
                </p>
            </DetailHeader>
            <SimpleTrackList label={album.title} tracks={tracks} album />
            {(label ?? copyright) && (
                <footer class="album-footer">
                    {label && <p>{label}</p>}
                    {copyright && <p>{copyright}</p>}
                </footer>
            )}
        </>
    );
}
