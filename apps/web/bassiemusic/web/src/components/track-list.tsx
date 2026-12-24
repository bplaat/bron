/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { type ComponentChildren } from 'preact';
import { useEffect, useLayoutEffect, useRef, useState } from 'preact/hooks';
import { type Track } from '../../src-gen/api.ts';
import { formatDateTime, formatNumber, t } from '../services/i18n.service.ts';
import { $playing, $track } from '../services/player.service.ts';
import { isDesktop } from '../services/session.service.ts';
import { cx, formatDuration } from '../utils.ts';
import { ArtistLinks } from './artist-links.tsx';
import { IconButton, LikeButton } from './buttons.tsx';
import { CatalogTag, ExplicitTag } from './cards.tsx';
import { Cover } from './cover.tsx';
import { AlbumIcon, DotsIcon, DragIcon, OfflineIcon, PauseIcon, PlayIcon, VolumeHighIcon } from './icons.tsx';
import { openMenu } from './menu.tsx';
import { trackMenu, type TrackMenuContext } from './track-menu.tsx';

// All rows have the same height, see .track-row in app.css
const ROW_HEIGHT = 56;
// Rows outside of the view that are rendered, for fast scrolling and keyboard focus
const OVERSCAN = 8;
const SCROLL_EDGE = 60;

export interface TrackRow {
    key: string | number;
    track?: Track;
    // The number in the first column
    number?: number;
    // The row is not a track, but the start of this disc
    disc?: number;
    playedAt?: string;
}

interface TrackListProps {
    label: string;
    // Albums show the track numbers of the album and no covers
    variant?: 'album' | 'history';
    count: number;
    // Rows that are not loaded yet are undefined
    row: (index: number) => TrackRow | undefined;
    isCurrent?: (index: number, track: Track) => boolean;
    onPlay: (index: number) => void;
    // Called with the rows that are in view
    onRange?: (first: number, last: number) => void;
    // Makes the order of the rows changeable
    onMove?: (from: number, to: number) => void;
    menuContext?: (index: number) => TrackMenuContext;
}

interface Drag {
    from: number;
    to: number;
}

export function TrackList(props: TrackListProps) {
    const { label, variant, count, row, isCurrent, onPlay, onRange, onMove, menuContext } = props;
    const bodyRef = useRef<HTMLDivElement>(null);
    const [range, setRange] = useState({ first: 0, last: Math.min(count, 20) });
    const [drag, setDrag] = useState<Drag | null>(null);
    const [announcement, setAnnouncement] = useState('');
    // The row that gets its focus back after moving it with the keyboard
    const focusKey = useRef<string | number | null>(null);

    useLayoutEffect(() => {
        const body = bodyRef.current!;
        const main = body.closest('.main')!;
        function update() {
            const top = main.getBoundingClientRect().top - body.getBoundingClientRect().top;
            const first = Math.max(0, Math.floor(top / ROW_HEIGHT) - OVERSCAN);
            const last = Math.min(count, Math.ceil((top + main.clientHeight) / ROW_HEIGHT) + OVERSCAN);
            setRange((range) => (range.first === first && range.last === last ? range : { first, last }));
        }
        update();
        main.addEventListener('scroll', update, { passive: true });
        const observer = new ResizeObserver(update);
        observer.observe(main);
        observer.observe(main.firstElementChild!);
        return () => {
            main.removeEventListener('scroll', update);
            observer.disconnect();
        };
    }, [count]);

    const first = Math.min(range.first, count);
    const last = Math.min(range.last, count);
    useEffect(() => {
        if (last > first) onRange?.(first, last - 1);
    }, [first, last, onRange]);

    useLayoutEffect(() => {
        if (focusKey.current === null) return;
        bodyRef.current!.querySelector<HTMLElement>(`[data-key="${focusKey.current}"] .track-drag`)?.focus();
        focusKey.current = null;
    });

    function moveWithKeyboard(event: KeyboardEvent, from: number) {
        const to = from + ({ ArrowUp: -1, ArrowDown: 1 }[event.key] ?? 0);
        if (to === from || event.shiftKey) return;
        event.preventDefault();
        event.stopPropagation();
        if (to < 0 || to >= count) return;
        const item = row(from)!;
        focusKey.current = item.key;
        setAnnouncement(t('track.moved', item.track!.title, to + 1));
        onMove!(from, to);
    }

    // Listens on the window, as the row that started it is not rendered anymore when it is scrolled out of view
    function startDrag(event: PointerEvent, from: number) {
        if (event.button !== 0) return;
        event.preventDefault();
        const body = bodyRef.current!;
        const main = body.closest('.main')!;
        let pointerY = event.clientY;
        let to = from;
        let frame = 0;
        const update = () => {
            const bounds = main.getBoundingClientRect();
            const edge =
                Math.min(0, pointerY - bounds.top - SCROLL_EDGE) || Math.max(0, pointerY - bounds.bottom + SCROLL_EDGE);
            main.scrollTop += edge / 4;
            const index = Math.floor((pointerY - body.getBoundingClientRect().top) / ROW_HEIGHT);
            to = Math.max(0, Math.min(count - 1, index));
            setDrag((drag) => (drag?.to === to ? drag : { from, to }));
            frame = requestAnimationFrame(update);
        };
        const move = (event: PointerEvent) => (pointerY = event.clientY);
        const end = (event: Event) => {
            cancelAnimationFrame(frame);
            window.removeEventListener('pointermove', move);
            window.removeEventListener('pointerup', end);
            window.removeEventListener('pointercancel', end);
            window.removeEventListener('keydown', cancel, true);
            setDrag(null);
            if (event.type === 'pointerup' && to !== from) onMove!(from, to);
        };
        const cancel = (event: KeyboardEvent) => {
            if (event.key !== 'Escape') return;
            event.stopPropagation();
            end(event);
        };
        window.addEventListener('pointermove', move);
        window.addEventListener('pointerup', end);
        window.addEventListener('pointercancel', end);
        window.addEventListener('keydown', cancel, true);
        update();
    }

    const rows: ComponentChildren[] = [];
    for (let index = first; index < last; index++) {
        const item = row(index);
        const dropClass =
            drag?.to === index && drag.from !== index && (drag.to < drag.from ? 'is-drop-before' : 'is-drop-after');
        rows.push(
            <Row
                key={item?.key ?? `loading-${index}`}
                index={index}
                item={item}
                variant={variant}
                current={item?.track !== undefined && (isCurrent ?? isCurrentTrack)(index, item.track)}
                class={cx(dropClass, drag?.from === index && 'is-dragged')}
                menuContext={menuContext}
                onPlay={onPlay}
                dragHandle={
                    onMove && (
                        <button
                            class="button track-drag"
                            type="button"
                            title={t('track.move')}
                            aria-label={t('track.move_item', item?.track?.title ?? '')}
                            onPointerDown={(event) => startDrag(event, index)}
                            onKeyDown={(event) => moveWithKeyboard(event, index)}
                        >
                            <DragIcon />
                        </button>
                    )
                }
            />,
        );
    }

    return (
        <div
            class={cx('track-list', variant && `is-${variant}`, onMove && 'is-movable')}
            role="table"
            aria-label={label}
            aria-rowcount={count + 1}
        >
            <div role="rowgroup" class="track-head">
                <div class="track-row" role="row" aria-rowindex={1}>
                    <span role="columnheader" class="track-number">
                        #
                    </span>
                    {!variant && <span class="track-cover" aria-hidden="true" />}
                    {variant === 'history' && <span class="track-cover" aria-hidden="true" />}
                    <span role="columnheader">{t('track.title')}</span>
                    {variant !== 'album' && (
                        <span role="columnheader" class="track-album">
                            {t('track.album')}
                        </span>
                    )}
                    <span role="columnheader" class="track-duration">
                        {t('track.duration')}
                    </span>
                    <span role="columnheader" class="track-plays">
                        {t(variant === 'history' ? 'track.played_at' : 'track.plays')}
                    </span>
                    <span role="columnheader" class="track-actions" aria-label={t('track.actions')} />
                </div>
            </div>
            <div ref={bodyRef} class="track-body" role="rowgroup" style={{ height: `${count * ROW_HEIGHT}px` }}>
                <div style={{ transform: `translateY(${first * ROW_HEIGHT}px)` }}>{rows}</div>
            </div>
            <span class="is-sr-only" aria-live="polite">
                {announcement}
            </span>
        </div>
    );
}

const isCurrentTrack = (_: number, track: Track) => $track.value?.id === track.id;

interface RowProps {
    index: number;
    item: TrackRow | undefined;
    variant: TrackListProps['variant'];
    current: boolean;
    class: string;
    menuContext: TrackListProps['menuContext'];
    onPlay: (index: number) => void;
    dragHandle: ComponentChildren;
}

function Row({ index, item, variant, current, class: className, menuContext, onPlay, dragHandle }: RowProps) {
    if (!item?.track) {
        return (
            <div class="track-row" role="row" aria-rowindex={index + 2} data-key={item?.key}>
                {item?.disc !== undefined ? (
                    <>
                        <span class="track-number" role="cell">
                            <AlbumIcon />
                        </span>
                        <strong class="track-disc" role="cell">
                            {t('track.disc', item.disc)}
                        </strong>
                    </>
                ) : (
                    <span class="track-loading" role="cell" aria-label={t('app.loading')} />
                )}
            </div>
        );
    }

    const { track, number = index + 1, playedAt } = item;
    const playing = current && $playing.value;
    const open = (event: MouseEvent) => openMenu(event, track.title, trackMenu(track, menuContext?.(index)));

    // On a touch screen the whole row is the play button, the links in it are in the menu
    function handleClick(event: MouseEvent) {
        if ((event.target as Element).closest('a, button') || !window.matchMedia('(hover: none)').matches) return;
        onPlay(index);
    }

    return (
        <div
            class={cx('track-row', current && 'is-current', !track.available && 'is-unavailable', className)}
            role="row"
            aria-rowindex={index + 2}
            aria-current={current ? 'true' : undefined}
            data-key={item.key}
            onClick={handleClick}
            onDblClick={(event) => !(event.target as Element).closest('a, button') && onPlay(index)}
            onContextMenu={open}
        >
            <span class="track-number" role="cell">
                <span class="track-index">{current ? <VolumeHighIcon /> : number || '-'}</span>
                <IconButton
                    icon={playing ? PauseIcon : PlayIcon}
                    label={t(playing ? 'player.pause' : 'player.play_item', track.title)}
                    class="track-play"
                    disabled={!track.available}
                    onClick={() => onPlay(index)}
                />
            </span>
            {variant !== 'album' && (
                <a class="track-cover" href={`/albums/${track.albumId}`} tabIndex={-1} aria-hidden="true">
                    <Cover coverId={track.coverId} size={128} />
                </a>
            )}
            <span class="track-title" role="cell">
                {variant === 'album' ? (
                    <strong class="ellipsis" title={track.title}>
                        {track.title}
                    </strong>
                ) : (
                    <a class="ellipsis" href={`/albums/${track.albumId}`} title={track.title}>
                        <strong>{track.title}</strong>
                    </a>
                )}
                <span class="ellipsis">
                    {track.catalog && <CatalogTag />}
                    {track.explicit && <ExplicitTag />}
                    {isDesktop() && track.local && (
                        <span title={t('offline.downloaded')}>
                            <OfflineIcon class="is-tiny" />
                        </span>
                    )}
                    <ArtistLinks artists={track.artists} fallback={track.artist} />
                </span>
            </span>
            {variant !== 'album' && (
                <span class="track-album ellipsis" role="cell">
                    <a href={`/albums/${track.albumId}`} title={track.album}>
                        {track.album}
                    </a>
                </span>
            )}
            <span class="track-duration" role="cell">
                {formatDuration(track.durationMs / 1000)}
            </span>
            <span class="track-plays" role="cell">
                {playedAt ? formatDateTime(playedAt) : formatNumber(track.playCount)}
            </span>
            <span class="track-actions" role="cell">
                <LikeButton itemType="track" item={track} class="track-like" />
                <IconButton icon={DotsIcon} label={t('track.options')} aria-haspopup="menu" onClick={open} />
                {dragHandle}
            </span>
        </div>
    );
}
