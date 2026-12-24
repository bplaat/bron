/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// Decoding a track costs time and memory, so a start does not wait longer than this for it
const START_TIMEOUT = 500;
const TIME_UPDATE_INTERVAL = 250;
// The end of a track can be told a bit early
const MAX_EARLY_END = 0.1;
// Starting now would be a bit later, at an unknown time
const START_DELAY = 0.01;
const SILENCE_DURATION = 10;
const SILENCE_RATE = 8000;
const ELEMENT_EVENTS = [
    'loadedmetadata',
    'play',
    'pause',
    'waiting',
    'canplay',
    'playing',
    'timeupdate',
    'ended',
    'error',
];

// A WAV file, as not every browser plays a file from a server without range requests
function silence(): Blob {
    const size = SILENCE_DURATION * SILENCE_RATE;
    const data = new Uint8Array(44 + size).fill(128);
    const view = new DataView(data.buffer);
    const encoder = new TextEncoder();
    encoder.encodeInto('RIFF', data);
    view.setUint32(4, 36 + size, true);
    encoder.encodeInto('WAVEfmt ', data.subarray(8));
    view.setUint32(16, 16, true);
    // PCM with one channel of one byte
    view.setUint16(20, 1, true);
    view.setUint16(22, 1, true);
    view.setUint32(24, SILENCE_RATE, true);
    view.setUint32(28, SILENCE_RATE, true);
    view.setUint16(32, 1, true);
    view.setUint16(34, 8, true);
    encoder.encodeInto('data', data.subarray(36));
    view.setUint32(40, size, true);
    return new Blob([data], { type: 'audio/wav' });
}

interface NextSound {
    id: string;
    controller: AbortController;
    buffer: AudioBuffer | null;
    node: AudioBufferSourceNode | null;
    startsAt: number;
}

// Plays like an audio element, but media elements always leave a gap between two tracks. So it decodes tracks
// completely when it can, and starts the next one at the exact sample where the current one ends.
export class GaplessAudio extends EventTarget {
    readonly #element = new Audio();
    // Fills the cache of the browser with the start of a next track that is not decoded
    readonly #preloader = new Audio();
    // Browsers only show the media controls and handle the media keys when a media element plays
    readonly #silence = new Audio(URL.createObjectURL(silence()));
    #context: AudioContext | null = null;
    #gain: GainNode | null = null;
    #volume = 1;

    // The decoded track that plays instead of the element
    #id: string | null = null;
    #buffer: AudioBuffer | null = null;
    #node: AudioBufferSourceNode | null = null;
    // When the start of the track was, on the clock of the context
    #startedAt = 0;
    #pausedAt = 0;
    #next: NextSound | null = null;
    #loading: AbortController | null = null;

    constructor() {
        super();
        this.#element.preload = 'auto';
        this.#preloader.preload = 'auto';
        for (const type of ELEMENT_EVENTS) {
            this.#element.addEventListener(type, () => !this.#buffer && this.#emit(type));
        }
        this.#silence.loop = true;
        // The system can also pause it, like when the headphones are gone
        this.#silence.addEventListener('pause', () => this.#silence.paused && this.pause());
        setInterval(() => this.#node && this.#emit('timeupdate'), TIME_UPDATE_INTERVAL);
    }

    #emit(type: string) {
        this.dispatchEvent(new Event(type));
    }

    // MARK: State
    get currentTime(): number {
        if (!this.#buffer) return this.#element.currentTime;
        if (!this.#node) return this.#pausedAt;
        return Math.min(Math.max(0, this.#context!.currentTime - this.#startedAt), this.#buffer.duration);
    }

    set currentTime(time: number) {
        if (!this.#buffer) {
            this.#element.currentTime = time;
            return;
        }
        const isPlaying = this.#node !== null;
        this.#stopNode();
        this.#pausedAt = Math.min(time, this.#buffer.duration);
        if (isPlaying) this.#startNode();
    }

    get duration(): number {
        return this.#buffer?.duration ?? this.#element.duration;
    }

    get paused(): boolean {
        return this.#buffer ? !this.#node : this.#element.paused;
    }

    get ended(): boolean {
        return !this.#buffer && this.#element.ended;
    }

    get error(): MediaError | null {
        return this.#buffer ? null : this.#element.error;
    }

    get isLoaded(): boolean {
        return this.#buffer !== null || this.#element.readyState !== HTMLMediaElement.HAVE_NOTHING;
    }

    get hasSource(): boolean {
        return this.#buffer !== null || this.#element.hasAttribute('src');
    }

    setVolume(volume: number, muted: boolean) {
        this.#element.volume = volume;
        this.#element.muted = muted;
        this.#volume = muted ? 0 : volume;
        if (this.#gain) this.#gain.gain.value = this.#volume;
    }

    // MARK: Loading
    // Loads a track, or goes on with the next one that already plays. Without a url to decode, or when that takes too
    // long, the element plays the source.
    async load(id: string, url: string | null, source: () => Promise<string>) {
        const next = this.#next;
        if (next?.id === id && next.buffer) {
            // The user skips to it before the current one has ended
            if (next.startsAt - (this.#context?.currentTime ?? 0) > MAX_EARLY_END) this.#unscheduleNext();
            this.#next = null;
            this.#clear();
            this.#node = next.node;
            this.#startedAt = next.startsAt;
            this.#use(id, next.buffer);
            if (this.#node) {
                this.#listenToEnd(this.#node);
                this.#emit('playing');
            }
            return;
        }

        this.unload();
        const loading = new AbortController();
        this.#loading = loading;
        if (url) {
            // Only works for sure in the click of the user, so before waiting
            void this.#getContext().resume();
            const timeout = setTimeout(() => loading.abort(), START_TIMEOUT);
            // Decoding can't be stopped, so don't wait for it either
            const aborted = new Promise<null>((resolve) => {
                loading.signal.addEventListener('abort', () => resolve(null));
            });
            const buffer = await Promise.race([this.#decode(url, loading.signal), aborted]);
            clearTimeout(timeout);
            if (this.#loading !== loading) return;
            if (buffer) {
                this.#use(id, buffer);
                return;
            }
        }
        const src = await source();
        if (this.#loading === loading) this.#element.src = src;
    }

    unload() {
        this.clearNext();
        this.#clear();
        this.#silence.pause();
    }

    #clear() {
        this.#loading?.abort();
        this.#loading = null;
        this.#stopNode();
        this.#id = null;
        this.#buffer = null;
        this.#pausedAt = 0;
        if (this.#element.hasAttribute('src')) {
            this.#element.removeAttribute('src');
            this.#element.load();
        }
    }

    #use(id: string, buffer: AudioBuffer) {
        this.#id = id;
        this.#buffer = buffer;
        this.#emit('loadedmetadata');
        this.#emit('canplay');
    }

    #getContext(): AudioContext {
        if (!this.#context) {
            this.#context = new AudioContext({ latencyHint: 'playback' });
            this.#gain = this.#context.createGain();
            this.#gain.gain.value = this.#volume;
            this.#gain.connect(this.#context.destination);
        }
        return this.#context;
    }

    // Everything that goes wrong here is tried again by the element, which also has the error handling
    async #decode(url: string, signal: AbortSignal): Promise<AudioBuffer | null> {
        try {
            const res = await fetch(url, { signal });
            if (!res.ok) return null;
            const buffer = await this.#getContext().decodeAudioData(await res.arrayBuffer());
            return signal.aborted ? null : buffer;
        } catch {
            return null;
        }
    }

    // MARK: Playing
    async play() {
        if (!this.#buffer) {
            await this.#element.play();
            return;
        }
        if (this.#node) return;
        void this.#getContext().resume();
        this.#silence.play().catch(() => {});
        this.#startNode();
        this.#emit('play');
        this.#emit('playing');
    }

    pause() {
        if (!this.#buffer) {
            this.#element.pause();
            return;
        }
        if (!this.#node) return;
        const position = this.currentTime;
        this.#stopNode();
        this.#pausedAt = position;
        this.#silence.pause();
        this.#emit('pause');
    }

    #startNode() {
        const startsAt = this.#getContext().currentTime + START_DELAY;
        this.#startedAt = startsAt - this.#pausedAt;
        this.#node = this.#createNode(this.#buffer!);
        this.#node.start(startsAt, this.#pausedAt);
        this.#listenToEnd(this.#node);
        this.#scheduleNext();
    }

    #createNode(buffer: AudioBuffer): AudioBufferSourceNode {
        const node = this.#getContext().createBufferSource();
        node.buffer = buffer;
        node.connect(this.#gain!);
        return node;
    }

    #listenToEnd(node: AudioBufferSourceNode) {
        node.onended = () => {
            if (this.#node !== node) return;
            this.#node = null;
            this.#pausedAt = this.#buffer!.duration;
            this.#emit('ended');
        };
    }

    #stopNode() {
        const node = this.#node;
        this.#node = null;
        node?.stop();
        this.#unscheduleNext();
    }

    // MARK: Next
    get nextId(): string | null {
        return this.#next?.id ?? null;
    }

    // Decodes the next track, which starts when the current one ends and is then loaded
    async prepareNext(id: string, url: string | null, source: () => Promise<string>) {
        this.clearNext();
        const next: NextSound = { id, controller: new AbortController(), buffer: null, node: null, startsAt: 0 };
        this.#next = next;
        if (!url) {
            this.#preloader.src = await source();
            return;
        }
        next.buffer = id === this.#id ? this.#buffer : await this.#decode(url, next.controller.signal);
        if (this.#next === next) this.#scheduleNext();
    }

    clearNext() {
        this.#next?.controller.abort();
        this.#unscheduleNext();
        this.#next = null;
    }

    #scheduleNext() {
        const next = this.#next;
        if (!next?.buffer || next.node || !this.#node) return;
        next.startsAt = this.#startedAt + this.#buffer!.duration;
        // Too late to be exact, it starts when the current one has ended
        if (next.startsAt <= this.#context!.currentTime) return;
        next.node = this.#createNode(next.buffer);
        next.node.start(next.startsAt);
    }

    #unscheduleNext() {
        const next = this.#next;
        if (!next?.node) return;
        next.node.stop();
        next.node = null;
    }
}
