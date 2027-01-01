/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { signal } from '@preact/signals';
import { AlertCircleIcon, CheckCircleIcon } from './icons.tsx';
import './toast.css';

const TOAST_DURATION = 3000;

interface ToastMessage {
    id: number;
    message: string;
    error: boolean;
}

let nextId = 0;
const $toasts = signal<ToastMessage[]>([]);

// Show a short message at the bottom of the window, a Toaster must be rendered once
export function showToast(message: string, { error = false }: { error?: boolean } = {}) {
    const toast = { id: nextId++, message, error };
    $toasts.value = [...$toasts.value, toast];
    setTimeout(() => {
        $toasts.value = $toasts.value.filter((other) => other.id !== toast.id);
    }, TOAST_DURATION);
}

export function Toaster() {
    return (
        <div class="toaster" role="status" aria-live="polite">
            {$toasts.value.map((toast) => (
                <div key={toast.id} class={toast.error ? 'toast is-danger' : 'toast'}>
                    {toast.error ? <AlertCircleIcon class="is-sm" /> : <CheckCircleIcon class="is-sm" />}
                    {toast.message}
                </div>
            ))}
        </div>
    );
}
