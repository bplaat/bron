/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// IPC helpers of the native side

// Preferences are stored natively by the Rust side, it sends them before restoring the last file
export const preferences = {
    values: {},
    get(key) {
        const value = this.values[key];
        return value === undefined ? null : value;
    },
    set(key, value) {
        this.values[key] = value;
        window.ipc.send({ type: 'setPreference', key, value });
    },
    remove(key) {
        delete this.values[key];
        window.ipc.send({ type: 'setPreference', key, value: null });
    },
};

export function showMessage(title, description, level = 'error') {
    return window.ipc.request({ type: 'showMessage', title, description, level });
}

export async function confirmAction(title, description, confirm) {
    const { confirmed } = await window.ipc.request({
        type: 'showMessage',
        title,
        description,
        level: 'warning',
        confirm,
    });
    return confirmed;
}

// Calls a JSON API route over IPC, database errors are returned in the error field of the result
export async function api(path, method = 'GET', body = null) {
    const { data } = await window.ipc.request({ type: 'apiRequest', method, path, body });
    return data;
}

export function tableUrl(table, path) {
    return `/api/table/${encodeURIComponent(table)}/${path}`;
}
