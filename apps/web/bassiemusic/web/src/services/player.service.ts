/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { batch, computed, effect, signal } from '@preact/signals';
import { type PlayItem, type Track } from '../../src-gen/api.ts';
import { moved, randomUuid, shuffled } from '../utils.ts';
import { request } from './api.service.ts';
import { GaplessAudio } from './gapless-audio.ts';
import { t } from './i18n.service.ts';
import { coverUrl, refreshMediaToken, trackSource, trackUrl } from './media.service.ts';
import { $authUser } from './session.service.ts';
import { showToast } from './toast.service.ts';

const SEEK_STEP = 10;
// The previous button starts the current track again after this time
const PREVIOUS_RESTART = 3;
const PRELOAD_BEFORE = 30;
// A decoded track takes about 20 MB of memory for each minute
const MAX_DECODED_DURATION = 10 * 60 * 1000;
const PLAY_COUNTED_AFTER = 4 * 60;
const SAVE_DELAY = 1000;
const SAVE_INTERVAL = 15 * 1000;
const RECONNECT_INTERVAL = 5 * 1000;
const STALL_TIMEOUT = 20 * 1000;
// Stop after this many tracks in a row that can not be played, instead of racing through the queue
const MAX_FAILURES = 3;
const VOLUME_KEY = 'volume';
const PLAYER_KEY = 'player';
const MAX_SAVED_TRACKS = 500;

export type RepeatMode = 'none' | 'all' | 'one';

// The same track can be in the queue more than once, so each place has its own key
interface QueueItem {
    key: number;
    track: Track;
}

let nextKey = 0;
const toItems = (tracks: Track[]): QueueItem[] =>
    tracks.filter((track) => track.available).map((track) => ({ key: nextKey++, track }));

// MARK: State
export const $queue = signal<QueueItem[]>([]);
export const $position = signal(0);
export const $track = computed(() => $queue.value[$position.value]?.track ?? null);
export const $playing = signal(false);
export const $buffering = signal(false);
export const $reconnecting = signal(false);
export const $time = signal(0);
export const $duration = signal(0);
export const $shuffle = signal(false);
export const $repeat = signal<RepeatMode>('none');
export const $volume = signal(Number(localStorage.getItem(VOLUME_KEY) ?? 1));
export const $muted = signal(false);
export const $hasNext = computed(() => $repeat.value !== 'none' || $position.value < $queue.value.length - 1);

// The order before shuffling, to go back to
let unshuffled: QueueItem[] | null = null;
// Changes when other tracks are played, so late answers for the old queue are dropped
let queueVersion = 0;

const audio = new GaplessAudio();
// Phones only keep playing in the background with a media element, and have little memory
const isPhone = matchMedia('(pointer: coarse)').matches;
const decodeUrl = (track: Track) => (isPhone || track.durationMs > MAX_DECODED_DURATION ? null : trackUrl(track));

// The track that plays after this one, when that is already known
const $next = computed(() => {
    const queue = $queue.value;
    if ($repeat.value === 'one') return $track.value;
    if ($position.value < queue.length - 1) return queue[$position.value + 1].track;
    return $repeat.value === 'all' && !$shuffle.value ? (queue[0]?.track ?? null) : null;
});
effect(() => {
    // After the end of a track the next one is the current one, and is taken over when it is loaded
    if (audio.nextId !== $next.value?.id && audio.nextId !== $track.value?.id) audio.clearNext();
});

let loadVersion = 0;
let loaded = false;
let resumeAt = 0;
let failures = 0;
let networkRetries = 0;
let stallTimeout: number | undefined;

effect(() => {
    audio.setVolume($volume.value, $muted.value);
});

// MARK: Loading
function load(autoplay: boolean, position = 0) {
    const track = $track.value;
    loadVersion++;
    clearTimeout(stallTimeout);
    $reconnecting.value = false;
    if (!track) {
        unload();
        return;
    }
    loaded = true;
    resumeAt = position;
    batch(() => {
        $time.value = position;
        $duration.value = track.durationMs / 1000;
        $playing.value = autoplay;
        $buffering.value = autoplay;
    });
    const version = loadVersion;
    void audio
        .load(track.id, decodeUrl(track), () => trackSource(track))
        .then(() => version === loadVersion && $playing.value && startAudio());
}

// Loads a track that the user or queue moved to, which counts as a new play
function loadNew(autoplay: boolean) {
    networkRetries = 0;
    resetListened();
    load(autoplay);
}

function unload() {
    loadVersion++;
    loaded = false;
    clearTimeout(stallTimeout);
    audio.unload();
    batch(() => {
        $playing.value = false;
        $buffering.value = false;
        $reconnecting.value = false;
        $time.value = 0;
        $duration.value = ($track.value?.durationMs ?? 0) / 1000;
    });
}

function startAudio() {
    audio.play().catch((err: DOMException) => {
        // Browsers only allow sound after a click, other errors come in the error event
        if (err.name === 'NotAllowedError') $playing.value = false;
    });
}

audio.addEventListener('loadedmetadata', () => {
    if (Number.isFinite(audio.duration)) $duration.value = audio.duration;
    if (resumeAt > 0) audio.currentTime = resumeAt;
    resumeAt = 0;
});

audio.addEventListener('play', () => ($playing.value = true));
// The browser or system can also pause, but the end of a track is not a pause
audio.addEventListener('pause', () => {
    if (!audio.ended && !audio.error) $playing.value = false;
});

function setBuffering(buffering: boolean) {
    $buffering.value = buffering;
    clearTimeout(stallTimeout);
    if (buffering) stallTimeout = window.setTimeout(() => $playing.value && void handleError(), STALL_TIMEOUT);
}
audio.addEventListener('waiting', () => setBuffering(true));
audio.addEventListener('canplay', () => setBuffering(false));
audio.addEventListener('playing', () => {
    setBuffering(false);
    failures = 0;
    networkRetries = 0;
});

audio.addEventListener('timeupdate', () => {
    if (resumeAt > 0) return;
    $time.value = audio.currentTime;
    countListened();
    if (audio.duration - audio.currentTime < PRELOAD_BEFORE) preloadNext();
    updatePositionState();
});

audio.addEventListener('ended', () => {
    if ($repeat.value === 'one') loadNew(true);
    else advance();
});

function preloadNext() {
    const next = $next.value;
    if (next && audio.nextId !== next.id) {
        void audio.prepareNext(next.id, decodeUrl(next), () => trackSource(next));
    }
}

// MARK: Errors
audio.addEventListener('error', () => void handleError());

// Media elements do not tell why a file does not play, so ask the server for the file
async function handleError() {
    const track = $track.value;
    if (!loaded || !track) return;
    const version = loadVersion;
    const position = resumeAt || audio.currentTime;
    const previousUrl = trackUrl(track);
    clearTimeout(stallTimeout);
    const { status } = await request(`/api/tracks/${track.id}/file`, { method: 'HEAD' });
    if (version !== loadVersion || !$authUser.value) return;

    if (status >= 500) {
        waitForConnection(position);
        return;
    }
    if (status === 404) {
        skipBroken(t('player.missing', track.title));
        return;
    }

    await refreshMediaToken().catch(() => {});
    if (version !== loadVersion) return;
    // The media token was expired, or the connection was only gone for a moment
    const tokenChanged = trackUrl(track) !== previousUrl;
    if (tokenChanged || (audio.error?.code !== MediaError.MEDIA_ERR_DECODE && networkRetries < 1)) {
        networkRetries++;
        load($playing.value, position);
        return;
    }
    skipBroken(t('player.unsupported', track.title, track.codec.toUpperCase()));
}

function waitForConnection(position: number) {
    const version = loadVersion;
    $reconnecting.value = true;
    $buffering.value = $playing.value;
    const retry = async () => {
        window.removeEventListener('online', retry);
        clearTimeout(timeout);
        if (version !== loadVersion) return;
        const track = $track.value;
        if (!track) return;
        const { status } = await request(`/api/tracks/${track.id}/file`, { method: 'HEAD' });
        if (version !== loadVersion) return;
        if (status >= 500) waitForConnection(position);
        else load($playing.value, position);
    };
    const timeout = setTimeout(retry, RECONNECT_INTERVAL);
    window.addEventListener('online', retry);
}

function skipBroken(message: string) {
    failures++;
    const wasPlaying = $playing.value;
    showToast(message, { error: true });
    if (wasPlaying && failures < Math.min(MAX_FAILURES, $queue.value.length) && $hasNext.value) {
        advance();
        return;
    }
    if (failures >= MAX_FAILURES) showToast(t('player.stopped'), { error: true });
    failures = 0;
    unload();
}

// MARK: Controls
export function play() {
    if (!$track.value) return;
    if (!loaded) {
        load(true, $time.value);
        return;
    }
    $playing.value = true;
    if (!$reconnecting.value && audio.hasSource) startAudio();
}

export function pause() {
    $playing.value = false;
    $buffering.value = false;
    audio.pause();
    savePlayer();
}

export function togglePlay() {
    if ($playing.value) pause();
    else play();
}

export function seek(time: number) {
    const position = Math.min(Math.max(0, time), $duration.value);
    $time.value = position;
    if (!loaded || !audio.isLoaded) resumeAt = position;
    else audio.currentTime = position;
    lastTime = position;
    updatePositionState();
    queueChanged();
}

export function seekBy(seconds: number) {
    seek($time.value + seconds);
}

export function jumpTo(position: number) {
    failures = 0;
    $position.value = position;
    loadNew(true);
    queueChanged();
}

// Goes to the next track, at the end of the queue only when it repeats
function advance() {
    if ($position.value < $queue.value.length - 1) {
        $position.value++;
        loadNew(true);
    } else {
        // Repeating a shuffled queue plays everything in a new order
        if ($shuffle.value && $repeat.value === 'all') $queue.value = shuffled($queue.value);
        $position.value = 0;
        if ($repeat.value === 'none') {
            resetListened();
            unload();
        } else {
            loadNew(true);
        }
    }
    queueChanged();
}

export function next() {
    if (!$hasNext.value) return;
    failures = 0;
    advance();
}

export function previous() {
    if ($time.value > PREVIOUS_RESTART || ($position.value === 0 && $repeat.value === 'none')) {
        seek(0);
        return;
    }
    jumpTo($position.value > 0 ? $position.value - 1 : $queue.value.length - 1);
}

export function setVolume(volume: number) {
    $volume.value = Math.min(1, Math.max(0, volume));
    $muted.value = false;
    localStorage.setItem(VOLUME_KEY, `${$volume.value}`);
}

export function toggleMute() {
    if ($volume.value === 0) setVolume(1);
    else $muted.value = !$muted.value;
}

export function cycleRepeat() {
    $repeat.value = ({ none: 'all', all: 'one', one: 'none' } as const)[$repeat.value];
    queueChanged();
}

// Shuffling changes the order of the queue itself, so every track plays once, the previous button works
// and the saved queue continues in the same order
export function toggleShuffle() {
    const current = $queue.value[$position.value];
    batch(() => {
        $shuffle.value = !$shuffle.value;
        if ($shuffle.value) {
            unshuffled = $queue.value;
            if (current) setShuffledQueue(current);
        } else if (unshuffled) {
            $queue.value = unshuffled;
            $position.value = Math.max(0, unshuffled.indexOf(current));
            unshuffled = null;
        }
    });
    queueChanged();
}

function setShuffledQueue(first: QueueItem) {
    $queue.value = [first, ...shuffled($queue.value.filter((item) => item !== first))];
    $position.value = 0;
}

// MARK: Queue

// Plays a list from an index, or from a random track when shuffling and no index is given. The rest of a
// long list can be added with more
export async function playTracks(tracks: Track[], index?: number, more?: () => Promise<Track[]>) {
    const start = index === undefined ? undefined : tracks[index];
    const items = toItems(tracks);
    if (items.length === 0 || (start && !start.available)) {
        showToast(t('player.nothing'), { error: true });
        return;
    }
    const version = ++queueVersion;
    const position = start ? tracks.slice(0, index).filter((track) => track.available).length : 0;
    failures = 0;
    batch(() => {
        $queue.value = items;
        $position.value = position;
        unshuffled = null;
        if ($shuffle.value) {
            unshuffled = items;
            setShuffledQueue(items[start ? position : Math.floor(Math.random() * items.length)]);
        }
    });
    loadNew(true);
    queueChanged();

    const moreTracks = await more?.().catch(() => []);
    if (moreTracks && version === queueVersion) appendItems(toItems(moreTracks), true);
}

export function playShuffled(tracks: Track[]) {
    $shuffle.value = true;
    void playTracks(tracks);
}

function appendItems(items: QueueItem[], shuffleIn: boolean) {
    if (unshuffled) unshuffled = [...unshuffled, ...items];
    const position = $position.value + 1;
    if ($shuffle.value && shuffleIn) {
        $queue.value = [...$queue.value.slice(0, position), ...shuffled([...$queue.value.slice(position), ...items])];
    } else {
        $queue.value = [...$queue.value, ...items];
    }
    queueChanged();
}

export function addToQueue(tracks: Track[]) {
    if ($queue.value.length === 0) {
        void playTracks(tracks, 0);
        return;
    }
    appendItems(toItems(tracks), false);
    showToast(t('player.added_queue'));
}

export function playNext(tracks: Track[]) {
    if ($queue.value.length === 0) {
        void playTracks(tracks, 0);
        return;
    }
    const items = toItems(tracks);
    const insert = (queue: QueueItem[]) => {
        const index = queue.indexOf($queue.value[$position.value]) + 1;
        return [...queue.slice(0, index), ...items, ...queue.slice(index)];
    };
    if (unshuffled) unshuffled = insert(unshuffled);
    $queue.value = insert($queue.value);
    queueChanged();
    showToast(t('player.added_next'));
}

export function removeFromQueue(index: number) {
    const item = $queue.value[index];
    const isCurrent = index === $position.value;
    batch(() => {
        unshuffled = unshuffled?.filter((other) => other !== item) ?? null;
        $queue.value = $queue.value.filter((other) => other !== item);
        if (index < $position.value) $position.value--;
        if ($position.value >= $queue.value.length) $position.value = 0;
    });
    if (isCurrent) loadNew($playing.value && $queue.value.length > 0);
    queueChanged();
}

export function moveInQueue(from: number, to: number) {
    const current = $queue.value[$position.value];
    batch(() => {
        $queue.value = moved($queue.value, from, to);
        $position.value = $queue.value.indexOf(current);
    });
    queueChanged();
}

export function clearQueue() {
    queueVersion++;
    batch(() => {
        $queue.value = [];
        $position.value = 0;
        unshuffled = null;
    });
    unload();
    queueChanged();
}

// MARK: Saving

// Each device has its own player, so it is only saved in this browser to continue after a reload
interface SavedPlayer {
    userId: string;
    tracks: Track[];
    position: number;
    time: number;
    shuffle: boolean;
    repeat: RepeatMode;
}

let saveTimeout: number | undefined;

function queueChanged() {
    clearTimeout(saveTimeout);
    saveTimeout = window.setTimeout(savePlayer, SAVE_DELAY);
}

function savePlayer() {
    clearTimeout(saveTimeout);
    const user = $authUser.value;
    if (!user) return;
    // The storage of a browser is small, so only the part of a long queue around the current track is saved
    const start = Math.max(0, $position.value - MAX_SAVED_TRACKS / 2);
    const saved: SavedPlayer = {
        userId: user.id,
        tracks: $queue.value.slice(start, start + MAX_SAVED_TRACKS).map(({ track }) => track),
        position: $position.value - start,
        time: $time.value,
        shuffle: $shuffle.value,
        repeat: $repeat.value,
    };
    localStorage.setItem(PLAYER_KEY, JSON.stringify(saved));
}

setInterval(() => $playing.value && savePlayer(), SAVE_INTERVAL);
window.addEventListener('pagehide', () => $track.value && savePlayer());

// Shows the last queue of this browser, paused at the place where it was
export function restorePlayer() {
    const saved: SavedPlayer | null = JSON.parse(localStorage.getItem(PLAYER_KEY) ?? 'null');
    if (!saved || saved.userId !== $authUser.value?.id || $queue.value.length > 0) return;
    batch(() => {
        $queue.value = toItems(saved.tracks);
        $position.value = saved.position;
        $shuffle.value = saved.shuffle;
        $repeat.value = saved.repeat;
        $time.value = saved.time;
        $duration.value = ($track.value?.durationMs ?? 0) / 1000;
    });
    resetListened($time.value);
}

// Forgets everything of the user after logging out
export function resetPlayer() {
    queueVersion++;
    batch(() => {
        $queue.value = [];
        $position.value = 0;
        $shuffle.value = false;
        $repeat.value = 'none';
    });
    unshuffled = null;
    clearTimeout(saveTimeout);
    localStorage.removeItem(PLAYER_KEY);
    pendingPlays = [];
    unload();
}

// MARK: Plays
let listened = 0;
let lastTime = 0;
let playedAt: string | null = null;
let playCounted = false;
let pendingPlays: PlayItem[] = [];

function resetListened(position = 0) {
    listened = 0;
    lastTime = position;
    playedAt = null;
    playCounted = false;
}

// Only counts the time that was really played, so seeking to the end is not a play
function countListened() {
    const elapsed = audio.currentTime - lastTime;
    lastTime = audio.currentTime;
    if (elapsed <= 0 || elapsed > 5 || audio.paused) return;
    playedAt ??= new Date().toISOString();
    listened += elapsed;
    if (playCounted || listened < Math.min($duration.value / 2, PLAY_COUNTED_AFTER)) return;
    playCounted = true;
    pendingPlays.push({ id: randomUuid(), trackId: $track.value!.id, playedAt });
    void sendPlays();
}

// Plays that can not be sent now go with the next one, the server ignores plays that it already has
async function sendPlays() {
    const plays = pendingPlays;
    const res = await request(`/api/users/${$authUser.value!.id}/plays`, { method: 'POST', body: { plays } });
    if (res.ok) pendingPlays = pendingPlays.filter((play) => !plays.includes(play));
}

// MARK: Media Session
if ('mediaSession' in navigator) {
    const session = navigator.mediaSession;
    const handlers: Partial<Record<MediaSessionAction, MediaSessionActionHandler>> = {
        play,
        pause,
        stop: pause,
        previoustrack: previous,
        nexttrack: next,
        seekbackward: ({ seekOffset }) => seekBy(-(seekOffset ?? SEEK_STEP)),
        seekforward: ({ seekOffset }) => seekBy(seekOffset ?? SEEK_STEP),
        seekto: ({ seekTime }) => seekTime !== undefined && seek(seekTime),
    };
    for (const [action, handler] of Object.entries(handlers)) {
        try {
            session.setActionHandler(action as MediaSessionAction, handler);
        } catch {
            // Not every browser knows every action
        }
    }

    effect(() => {
        const track = $track.value;
        session.metadata = track
            ? new MediaMetadata({
                  title: track.title,
                  artist: track.artist,
                  album: track.album,
                  artwork: track.coverId
                      ? ([128, 512] as const).map((size) => ({
                            src: coverUrl(track.coverId!, size),
                            sizes: `${size}x${size}`,
                            type: 'image/jpeg',
                        }))
                      : [{ src: '/assets/icon-512x512.png', sizes: '512x512', type: 'image/png' }],
              })
            : null;
    });
    effect(() => {
        session.playbackState = $track.value ? ($playing.value ? 'playing' : 'paused') : 'none';
    });
}

function updatePositionState() {
    if (!('mediaSession' in navigator) || !(audio.duration > 0) || !Number.isFinite(audio.duration)) return;
    navigator.mediaSession.setPositionState({
        duration: audio.duration,
        position: Math.min(audio.currentTime, audio.duration),
    });
}

// MARK: Keyboard
const SHORTCUTS: Record<string, () => void> = {
    ' ': togglePlay,
    ArrowLeft: () => seekBy(-SEEK_STEP),
    ArrowRight: () => seekBy(SEEK_STEP),
    'Shift+ArrowLeft': previous,
    'Shift+ArrowRight': next,
    'Shift+ArrowUp': () => setVolume($volume.value + 0.05),
    'Shift+ArrowDown': () => setVolume($volume.value - 0.05),
    m: toggleMute,
    s: toggleShuffle,
    r: cycleRepeat,
};

// Handles a key outside of text fields, menus and dialogs
export function handlePlayerKey(event: KeyboardEvent) {
    const shortcut = SHORTCUTS[(event.shiftKey ? 'Shift+' : '') + event.key];
    if (!shortcut || !$track.value) return;
    event.preventDefault();
    shortcut();
}
