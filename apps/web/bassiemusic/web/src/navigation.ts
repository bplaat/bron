/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { computed, signal } from '@preact/signals';
import { useEffect } from 'preact/hooks';
import { navigate as wouterNavigate } from 'wouter-preact/use-browser-location';

// Whether the last navigation was with the back or forward button, pages then show what they had before
let restored = false;
export const isRestored = () => restored;

// Registered before the listeners of the router, so pages can use it while they render
window.addEventListener('popstate', () => (restored = true));
for (const event of ['pushState', 'replaceState']) window.addEventListener(event, () => (restored = false));

// The place in the history is kept in its state, as the browser doesn't tell it
const $position = signal(readPosition());
const $lastPosition = signal($position.value);
export const $canGoBack = computed(() => $position.value > 0);
export const $canGoForward = computed(() => $position.value < $lastPosition.value);

function readPosition(): number {
    return (history.state as { position?: number } | null)?.position ?? 0;
}

// The method of the prototype doesn't send an event to the router
function writePosition() {
    History.prototype.replaceState.call(history, { ...history.state, position: $position.value }, '');
}

window.addEventListener('popstate', () => ($position.value = readPosition()));
window.addEventListener('replaceState', writePosition);
window.addEventListener('pushState', () => {
    $position.value++;
    $lastPosition.value = $position.value;
    writePosition();
});

export function navigate(to: string, options?: { replace?: boolean }) {
    wouterNavigate(to, options);
}

export function goBack(fallback: string) {
    if ($canGoBack.value) history.back();
    else navigate(fallback, { replace: true });
}

export function usePageTitle(title?: string) {
    useEffect(() => {
        document.title = title ? `${title} - BassieMusic` : 'BassieMusic';
    }, [title]);
}
