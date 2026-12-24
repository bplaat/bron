/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { useEffect, useState } from 'preact/hooks';
import { isRestored } from '../navigation.ts';
import { ApiError, getJson } from '../services/api.service.ts';

const MAX_CACHED = 50;
const cache = new Map<string, unknown>();

// The answers belong to the user that is logged in
export function clearFetchCache() {
    cache.clear();
}

interface Fetched<T> {
    data: T | undefined;
    // HTTP status when it could not load
    error: number | undefined;
    loading: boolean;
    reload: () => void;
    setData: (data: T) => void;
}

// Gets JSON from the server. Going back shows the data of the last time while it loads again. With keep the
// old data stays while another url loads.
export function useFetch<T>(url: string | null, { keep = false } = {}): Fetched<T> {
    const [state, setState] = useState<{ url: string | null; data?: T; error?: number }>(() => ({
        url,
        data: url && isRestored() ? (cache.get(url) as T | undefined) : undefined,
    }));
    const [version, setVersion] = useState(0);

    function setData(data: T) {
        cache.delete(url!);
        cache.set(url!, data);
        if (cache.size > MAX_CACHED) cache.delete(cache.keys().next().value!);
        setState({ url, data });
    }

    useEffect(() => {
        if (!url) return;
        const controller = new AbortController();
        getJson<T>(url, controller.signal).then(
            (data) => !controller.signal.aborted && setData(data),
            (err: unknown) => {
                if (controller.signal.aborted) return;
                const error = err instanceof ApiError ? err.status : 0;
                setState((state) => ({ url, data: state.url === url ? state.data : undefined, error }));
            },
        );
        return () => controller.abort();
    }, [url, version]);

    const current = state.url === url;
    const data = current || keep ? state.data : undefined;
    const error = current && !data ? state.error : undefined;
    return {
        data,
        error,
        loading: url !== null && (!current || (!state.data && !state.error)),
        reload: () => {
            setState((state) => ({ ...state, error: undefined }));
            setVersion((version) => version + 1);
        },
        setData,
    };
}
