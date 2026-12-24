/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { type Track, type TrackResponse } from '../../src-gen/api.ts';
import { useFetch } from '../hooks/use-fetch.ts';
import { formatDateTime, formatNumber, formatReleaseDate, t } from '../services/i18n.service.ts';
import { formatBytes, formatDuration } from '../utils.ts';
import { Dialog } from './dialog.tsx';
import { Loading, LoadError } from './states.tsx';

export function TrackDialog({ track, onClose }: { track: Track; onClose: () => void }) {
    const { data, error, reload } = useFetch<TrackResponse>(`/api/tracks/${track.id}`);
    return (
        <Dialog title={track.title} onClose={onClose}>
            {error !== undefined ? (
                <LoadError error={error} onRetry={reload} />
            ) : data ? (
                <TrackDetails {...data} />
            ) : (
                <Loading />
            )}
        </Dialog>
    );
}

const ofTotal = (number: number, total?: number) => (total ? t('details.of', number, total) : number);
const decibels = (gain?: number) => gain !== undefined && `${gain.toFixed(2)} dB`;

function TrackDetails({ track, path, bitrate, sampleRate, channels, metadata }: TrackResponse) {
    const music: [string, string | number | boolean | undefined][] = [
        [t('track.title'), track.title],
        [t('details.artist'), track.artist],
        [t('track.album'), track.album],
        [t('details.track'), track.track > 0 && ofTotal(track.track, metadata.trackTotal)],
        [t('details.disc'), ofTotal(track.disc, metadata.discTotal)],
        [t('details.date'), metadata.date ? formatReleaseDate(metadata.date) : metadata.year],
        [t('nav.genres'), metadata.genres.join(', ')],
        [t('details.composers'), metadata.composers.join(', ')],
        [t('details.bpm'), metadata.bpm],
        [t('details.compilation'), metadata.compilation && t('app.yes')],
        [t('track.explicit'), track.explicit && t('app.yes')],
        [t('details.label'), metadata.label],
        [t('details.copyright'), metadata.copyright],
        [t('details.comment'), metadata.comment],
        ['ISRC', metadata.isrc],
        [t('details.musicbrainz_track'), metadata.musicbrainzTrackId],
        [t('details.musicbrainz_album'), metadata.musicbrainzAlbumId],
        [t('details.track_gain'), decibels(metadata.trackGainDb)],
        [t('details.track_peak'), metadata.trackPeak],
        [t('details.album_gain'), decibels(metadata.albumGainDb)],
        [t('details.album_peak'), metadata.albumPeak],
    ];
    const file: typeof music = [
        [t('details.path'), path],
        [t('details.codec'), t(`codec.${track.codec}`)],
        [t('track.duration'), formatDuration(track.durationMs / 1000)],
        [t('details.size'), formatBytes(track.size)],
        [t('details.bitrate'), bitrate && `${formatNumber(Math.round(bitrate / 1000))} kbit/s`],
        [t('details.sample_rate'), sampleRate && `${formatNumber(sampleRate / 1000)} kHz`],
        [t('details.channels'), channels],
        [t('details.added'), formatDateTime(track.createdAt)],
    ];
    const extra = Object.entries(metadata.extra).map(([name, values]): (typeof music)[0] => [name, values.join('\n')]);
    return (
        <>
            <DetailsTable rows={music} />
            <h3 class="title is-6">{t('details.file')}</h3>
            {track.catalog ? <p class="block has-text-weak">{t('catalog.help')}</p> : <DetailsTable rows={file} />}
            {metadata.lyrics && (
                <>
                    <h3 class="title is-6">{t('details.lyrics')}</h3>
                    <p class="track-lyrics">{metadata.lyrics}</p>
                </>
            )}
            {extra.length > 0 && (
                <>
                    <h3 class="title is-6">{t('details.extra')}</h3>
                    <DetailsTable rows={extra} />
                </>
            )}
        </>
    );
}

function DetailsTable({ rows }: { rows: [string, string | number | boolean | undefined][] }) {
    return (
        <dl class="details-table">
            {rows
                .filter(([, value]) => value)
                .map(([name, value]) => (
                    <div key={name}>
                        <dt>{name}</dt>
                        <dd>{value}</dd>
                    </div>
                ))}
        </dl>
    );
}
