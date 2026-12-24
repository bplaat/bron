/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { signal } from '@preact/signals';

const TOAST_DURATION = 5000;

interface Toast {
    id: number;
    message: string;
    error: boolean;
}

let nextId = 0;
export const $toasts = signal<Toast[]>([]);

// Shows a short message above the player, the same message is never shown twice at the same time
export function showToast(message: string, { error = false }: { error?: boolean } = {}) {
    const id = nextId++;
    $toasts.value = [...$toasts.value.filter((toast) => toast.message !== message), { id, message, error }];
    setTimeout(() => dismissToast(id), TOAST_DURATION);
}

export function dismissToast(id: number) {
    $toasts.value = $toasts.value.filter((toast) => toast.id !== id);
}
