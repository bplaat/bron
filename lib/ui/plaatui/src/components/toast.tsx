/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { useEffect, useState } from 'preact/hooks';
import { AlertCircleIcon, CheckCircleIcon } from './icons.tsx';
import './toast.css';

const TOAST_DURATION = 3000;
// A toast with an action stays longer, so there is time to press it
const TOAST_ACTION_DURATION = 6000;

export interface ToastAction {
    label: string;
    onClick: () => void;
}

interface ToastMessage {
    id: number;
    message: string;
    error: boolean;
    action?: ToastAction;
}

let nextId = 0;
const listeners = new Set<(toast: ToastMessage) => void>();

// Show a short message at the bottom of the window, a Toaster must be rendered once
export function showToast(message: string, { error = false, action }: { error?: boolean; action?: ToastAction } = {}) {
    const toast = { id: nextId++, message, error, action };
    for (const listener of listeners) listener(toast);
}

export function Toaster() {
    const [toasts, setToasts] = useState<ToastMessage[]>([]);

    useEffect(() => {
        const timeouts = new Set<number>();
        function listener(toast: ToastMessage) {
            setToasts((toasts) => [...toasts, toast]);
            const timeout = window.setTimeout(
                () => {
                    timeouts.delete(timeout);
                    setToasts((toasts) => toasts.filter((t) => t.id !== toast.id));
                },
                toast.action ? TOAST_ACTION_DURATION : TOAST_DURATION,
            );
            timeouts.add(timeout);
        }
        listeners.add(listener);
        return () => {
            listeners.delete(listener);
            for (const timeout of timeouts) clearTimeout(timeout);
        };
    }, []);

    return (
        <div class="toaster" role="status" aria-live="polite">
            {toasts.map((toast) => (
                <div key={toast.id} class={toast.error ? 'toast is-danger' : 'toast'}>
                    {toast.error ? <AlertCircleIcon class="is-sm" /> : <CheckCircleIcon class="is-sm" />}
                    {toast.message}
                    {toast.action && (
                        <button
                            type="button"
                            class="toast-action"
                            onClick={() => {
                                toast.action!.onClick();
                                setToasts((toasts) => toasts.filter((t) => t.id !== toast.id));
                            }}
                        >
                            {toast.action.label}
                        </button>
                    )}
                </div>
            ))}
        </div>
    );
}
