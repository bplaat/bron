/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { type Ref } from 'preact';
import { useEffect, useRef, useState } from 'preact/hooks';
import { type Pagination } from '../../src-gen/api.ts';
import { isRestored } from '../navigation.ts';
import { ApiError, getJson } from '../services/api.service.ts';

interface ListState<T> {
    url: string;
    items: T[];
    page: number;
    total?: number;
    error?: number;
}

const MAX_CACHED = 10;
const cache = new Map<string, ListState<unknown>>();

export function clearListCache() {
    cache.clear();
}

export interface InfiniteList<T> {
    items: T[];
    total: number | undefined;
    error: number | undefined;
    loading: boolean;
    hasMore: boolean;
    sentinelRef: Ref<HTMLDivElement>;
    retry: () => void;
    setItems: (update: (items: T[]) => T[]) => void;
}

// Loads the pages of a list one by one. Attach sentinelRef to a .sentinel element below the list, the next
// page loads when it comes near the view. Going back shows all the pages that were loaded.
export function useInfiniteList<T>(url: string): InfiniteList<T> {
    const empty: ListState<T> = { url, items: [], page: 0 };
    const [state, setState] = useState<ListState<T>>(
        () => (isRestored() && (cache.get(url) as ListState<T> | undefined)) || empty,
    );
    const current = state.url === url ? state : empty;
    const hasMore = current.total !== undefined && current.items.length < current.total && !current.error;
    const loadingRef = useRef<AbortController | null>(null);
    const sentinelRef = useRef<HTMLDivElement>(null);

    async function load(page: number, items: T[]) {
        loadingRef.current?.abort();
        const controller = new AbortController();
        loadingRef.current = controller;
        try {
            const separator = url.includes('?') ? '&' : '?';
            const response = await getJson<{ data: T[]; pagination: Pagination }>(
                `${url}${separator}page=${page}`,
                controller.signal,
            );
            if (controller.signal.aborted) return;
            const { data, pagination } = response;
            // An empty page means that items were removed while scrolling
            const total = data.length === 0 ? items.length : pagination.total;
            const next = { url, items: [...items, ...data], page, total };
            cache.delete(url);
            cache.set(url, next);
            if (cache.size > MAX_CACHED) cache.delete(cache.keys().next().value!);
            setState(next);
        } catch (err) {
            if (controller.signal.aborted) return;
            setState({ url, items, page: page - 1, error: err instanceof ApiError ? err.status : 0 });
        }
    }

    useEffect(() => {
        if (current.page === 0) void load(1, []);
        return () => loadingRef.current?.abort();
    }, [url]);

    useEffect(() => {
        const sentinel = sentinelRef.current;
        if (!sentinel || !hasMore) return;
        const observer = new IntersectionObserver(
            ([entry]) => entry.isIntersecting && void load(current.page + 1, current.items),
            { root: sentinel.closest('.main'), rootMargin: '0px 0px 600px 0px' },
        );
        observer.observe(sentinel);
        return () => observer.disconnect();
        // Observe again after each page, as nothing fires while the sentinel stays in view
    }, [hasMore, state]);

    return {
        items: current.items,
        total: current.total,
        error: current.error,
        loading: current.total === undefined && current.error === undefined,
        hasMore,
        sentinelRef,
        retry: () => {
            setState({ ...current, error: undefined });
            void load(current.page + 1, current.items);
        },
        setItems: (update) => setState((state) => ({ ...state, items: update(state.items) })),
    };
}
