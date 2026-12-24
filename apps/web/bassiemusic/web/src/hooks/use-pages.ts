/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { useEffect, useMemo, useRef, useState } from 'preact/hooks';
import { type Pagination } from '../../src-gen/api.ts';
import { isRestored } from '../navigation.ts';
import { ApiError, getJson, withQuery } from '../services/api.service.ts';

const PAGE_LIMIT = 100;
// Do not load the pages that are only passed while dragging the scrollbar
const LOAD_DELAY = 80;

interface Pages<T> {
    url: string;
    pages: Map<number, T[]>;
    total?: number;
}

let lastPages: Pages<unknown> | null = null;

export function clearPageCache() {
    lastPages = null;
}

// Loads only the pages of a long list that are in view, so it can be scrolled to any place directly
export function usePages<T>(path: string, params: Record<string, string | boolean | null | undefined>) {
    const url = withQuery(path, { ...params, limit: PAGE_LIMIT });
    const list = useMemo<Pages<T>>(
        () =>
            isRestored() && lastPages?.url === url
                ? (lastPages as Pages<T>)
                : { url, pages: new Map(), total: undefined },
        [url],
    );
    const [, setVersion] = useState(0);
    const [error, setError] = useState<number>();
    const loadingRef = useRef(new Map<number, AbortController>());
    const timeoutRef = useRef<number | undefined>(undefined);

    async function load(page: number) {
        if (list.pages.has(page) || loadingRef.current.has(page)) return;
        const controller = new AbortController();
        loadingRef.current.set(page, controller);
        try {
            const { data, pagination } = await getJson<{ data: T[]; pagination: Pagination }>(
                `${url}${url.includes('?') ? '&' : '?'}page=${page + 1}`,
                controller.signal,
            );
            if (controller.signal.aborted) return;
            list.pages.set(page, data);
            list.total = pagination.total;
            lastPages = list;
            setError(undefined);
            setVersion((version) => version + 1);
        } catch (err) {
            if (!controller.signal.aborted) setError(err instanceof ApiError ? err.status : 0);
        } finally {
            if (loadingRef.current.get(page) === controller) loadingRef.current.delete(page);
        }
    }

    useEffect(() => {
        void load(0);
        return () => {
            clearTimeout(timeoutRef.current);
            for (const controller of loadingRef.current.values()) controller.abort();
            loadingRef.current.clear();
        };
    }, [list]);

    return {
        total: list.total,
        error: list.total === undefined ? error : undefined,
        get: (index: number): T | undefined => list.pages.get(Math.floor(index / PAGE_LIMIT))?.[index % PAGE_LIMIT],
        loadRange: (first: number, last: number) => {
            clearTimeout(timeoutRef.current);
            timeoutRef.current = window.setTimeout(() => {
                const lastPage = Math.floor(last / PAGE_LIMIT);
                for (let page = Math.floor(first / PAGE_LIMIT); page <= lastPage; page++) void load(page);
            }, LOAD_DELAY);
        },
        retry: () => {
            setError(undefined);
            void load(0);
        },
    };
}
