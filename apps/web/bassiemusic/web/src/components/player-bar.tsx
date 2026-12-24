/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { signal } from '@preact/signals';
import { useEffect, useRef } from 'preact/hooks';
import { type Track } from '../../src-gen/api.ts';
import { navigate } from '../navigation.ts';
import { t } from '../services/i18n.service.ts';
import {
    $buffering,
    $duration,
    $hasNext,
    $muted,
    $playing,
    $reconnecting,
    $repeat,
    $shuffle,
    $time,
    $track,
    $volume,
    cycleRepeat,
    next,
    previous,
    seek,
    seekBy,
    setVolume,
    toggleMute,
    togglePlay,
    toggleShuffle,
} from '../services/player.service.ts';
import { cx, formatDuration } from '../utils.ts';
import { ArtistLinks } from './artist-links.tsx';
import { IconButton, LikeButton } from './buttons.tsx';
import { Cover } from './cover.tsx';
import {
    ChevronDownIcon,
    DotsIcon,
    FastForwardIcon,
    PauseIcon,
    PlayIcon,
    PlaylistMusicIcon,
    RepeatIcon,
    RepeatOnceIcon,
    RewindIcon,
    ShuffleIcon,
    SkipNextIcon,
    SkipPreviousIcon,
    VolumeHighIcon,
    VolumeLowIcon,
    VolumeMediumIcon,
    VolumeOffIcon,
} from './icons.tsx';
import { openMenu } from './menu.tsx';
import { trackMenu } from './track-menu.tsx';

// The full player on small screens
export const $playerOpen = signal(false);

export function PlayerBar() {
    const track = $track.value;
    if (!track) return null;
    return (
        <section class="player" aria-label={t('player.label')}>
            <div class="player-track">
                <a class="player-cover" href={`/albums/${track.albumId}`} aria-label={track.album}>
                    <Cover coverId={track.coverId} size={128} eager />
                </a>
                <PlayerTitle track={track} />
                <LikeButton itemType="track" item={track} class="is-desktop-only" />
            </div>
            <ShuffleButton class="is-desktop-only" />
            <div class="buttons has-addons">
                <PreviousButton class="is-desktop-only" />
                <IconButton
                    icon={RewindIcon}
                    label={t('player.rewind')}
                    class="is-desktop-only"
                    onClick={() => seekBy(-10)}
                />
                <PlayButton />
                <IconButton
                    icon={FastForwardIcon}
                    label={t('player.forward')}
                    class="is-desktop-only"
                    onClick={() => seekBy(10)}
                />
                <NextButton />
            </div>
            <RepeatButton class="is-desktop-only" />
            <SeekSlider />
            <div class="player-end">
                <QueueButton />
                <VolumeButton />
            </div>
            <button
                class="player-open"
                type="button"
                aria-label={t('player.open')}
                onClick={() => ($playerOpen.value = true)}
            />
        </section>
    );
}

function PlayerTitle({ track }: { track: Track }) {
    return (
        <div class="player-title">
            <a class="ellipsis" href={`/albums/${track.albumId}`} title={track.title}>
                <strong>{track.title}</strong>
            </a>
            <span class={cx('ellipsis', $reconnecting.value && 'has-text-danger')} role="status">
                {$reconnecting.value ? (
                    t('player.reconnecting')
                ) : (
                    <ArtistLinks artists={track.artists} fallback={track.artist} />
                )}
            </span>
        </div>
    );
}

export function FullPlayer() {
    const track = $track.value;
    return $playerOpen.value && track && <FullPlayerContent track={track} />;
}

function FullPlayerContent({ track }: { track: Track }) {
    const ref = useRef<HTMLDivElement>(null);
    const close = () => ($playerOpen.value = false);

    // Close when going to another page, or when the window gets wide enough for the whole player bar
    useEffect(() => {
        ref.current!.querySelector('button')!.focus();
        const media = window.matchMedia('(min-width: 1024px)');
        window.addEventListener('popstate', close);
        window.addEventListener('pushState', close);
        media.addEventListener('change', close);
        return () => {
            window.removeEventListener('popstate', close);
            window.removeEventListener('pushState', close);
            media.removeEventListener('change', close);
        };
    }, []);

    return (
        <div
            ref={ref}
            class="full-player"
            role="dialog"
            aria-modal="true"
            aria-label={t('player.label')}
            onKeyDown={(event) => event.key === 'Escape' && close()}
        >
            <div class="full-player-head">
                <IconButton icon={ChevronDownIcon} label={t('player.close')} class="is-ghost" onClick={close} />
                <IconButton
                    icon={DotsIcon}
                    label={t('track.options')}
                    class="is-ghost"
                    aria-haspopup="menu"
                    onClick={(event) => openMenu(event, track.title, trackMenu(track))}
                />
            </div>
            <Cover key={track.id} coverId={track.coverId} size={512} eager alt={track.album} />
            <div class="full-player-title">
                <PlayerTitle track={track} />
                <LikeButton itemType="track" item={track} class="is-ghost" />
            </div>
            <SeekSlider />
            <div class="full-player-controls">
                <PreviousButton class="is-ghost is-large" />
                <PlayButton class="is-link is-large is-rounded" />
                <NextButton class="is-ghost is-large" />
            </div>
            <div class="full-player-controls">
                <ShuffleButton />
                <RepeatButton />
                <QueueButton />
                <VolumeButton />
            </div>
        </div>
    );
}

function PlayButton({ class: className }: { class?: string }) {
    const playing = $playing.value;
    return (
        <IconButton
            icon={playing ? PauseIcon : PlayIcon}
            label={t(playing ? 'player.pause' : 'player.play')}
            class={cx('player-play', playing && $buffering.value && 'is-buffering', className)}
            onClick={togglePlay}
        />
    );
}

function PreviousButton({ class: className }: { class?: string }) {
    return <IconButton icon={SkipPreviousIcon} label={t('player.previous')} class={className} onClick={previous} />;
}

function NextButton({ class: className }: { class?: string }) {
    return (
        <IconButton
            icon={SkipNextIcon}
            label={t('player.next')}
            class={className}
            disabled={!$hasNext.value}
            onClick={next}
        />
    );
}

function ShuffleButton({ class: className }: { class?: string }) {
    return (
        <IconButton
            icon={ShuffleIcon}
            label={t('player.shuffle')}
            pressed={$shuffle.value}
            class={cx($shuffle.value && 'is-link', className)}
            onClick={toggleShuffle}
        />
    );
}

function RepeatButton({ class: className }: { class?: string }) {
    const repeat = $repeat.value;
    return (
        <IconButton
            icon={repeat === 'one' ? RepeatOnceIcon : RepeatIcon}
            label={t(`player.repeat.${repeat}`)}
            class={cx(repeat !== 'none' && 'is-link', className)}
            onClick={cycleRepeat}
        />
    );
}

function QueueButton() {
    const open = window.location.pathname === '/queue';
    return (
        <IconButton
            icon={PlaylistMusicIcon}
            label={t(open ? 'player.close_queue' : 'player.open_queue')}
            pressed={open}
            class={cx(open && 'is-link')}
            onClick={() => (open ? history.back() : navigate('/queue'))}
        />
    );
}

function VolumeButton() {
    const volume = $muted.value ? 0 : $volume.value;
    const icon = [VolumeLowIcon, VolumeMediumIcon, VolumeHighIcon][Math.min(2, Math.floor(volume * 3))];
    return (
        <div class="volume">
            <IconButton
                icon={volume === 0 ? VolumeOffIcon : icon}
                label={t(volume === 0 ? 'player.unmute' : 'player.mute')}
                onClick={toggleMute}
            />
            <Slider
                label={t('player.volume')}
                value={volume}
                max={1}
                step={0.01}
                valueText={`${Math.round(volume * 100)}%`}
                onValue={setVolume}
            />
        </div>
    );
}

function SeekSlider() {
    const time = $time.value;
    const duration = $duration.value;
    return (
        <div class="seek">
            <span>{formatDuration(time)}</span>
            <Slider
                label={t('player.position')}
                value={time}
                max={duration}
                step={1}
                valueText={t('details.of', formatDuration(time), formatDuration(duration))}
                onValue={seek}
            />
            <span>-{formatDuration(duration - time)}</span>
        </div>
    );
}

interface SliderProps {
    label: string;
    value: number;
    max: number;
    step: number;
    valueText: string;
    onValue: (value: number) => void;
}

function Slider({ label, value, max, step, valueText, onValue }: SliderProps) {
    return (
        <input
            class="range"
            type="range"
            aria-label={label}
            aria-valuetext={valueText}
            min={0}
            max={max}
            step={step}
            value={value}
            style={{ '--value': `${max > 0 ? (value / max) * 100 : 0}%` }}
            onInput={(event) => onValue(event.currentTarget.valueAsNumber)}
        />
    );
}
