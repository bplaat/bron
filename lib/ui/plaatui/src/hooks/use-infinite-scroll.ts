/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { useEffect, useRef, useState } from 'preact/hooks';

export interface InfiniteScrollPage<T> {
    data: T[];
    pagination: { limit: number; total: number };
}

// Loads the pages of a list one by one. Attach `sentinelRef` to a `.sentinel` element below the
// list, the next page loads when it scrolls into view.
export function useInfiniteScroll<T>(
    fetchFn: (page: number, query?: string, signal?: AbortSignal) => Promise<InfiniteScrollPage<T>>,
    query = '',
) {
    const [items, setItems] = useState<T[]>([]);
    const [loading, setLoading] = useState(true);
    const [hasMore, setHasMore] = useState(false);
    const pageRef = useRef(1);
    const sentinelRef = useRef<HTMLDivElement>(null);
    const abortRef = useRef<AbortController | null>(null);

    async function fetchPage(page: number, signal: AbortSignal) {
        setLoading(true);
        try {
            const { data, pagination } = await fetchFn(page, query, signal);
            if (signal.aborted) return;
            setItems((prev) => (page === 1 ? data : [...prev, ...data]));
            setHasMore(page * pagination.limit < pagination.total);
            pageRef.current = page;
        } catch (err) {
            if (err instanceof DOMException && err.name === 'AbortError') return;
            throw err;
        } finally {
            if (!signal.aborted) setLoading(false);
        }
    }

    useEffect(() => {
        abortRef.current?.abort();
        const controller = new AbortController();
        abortRef.current = controller;
        setHasMore(false);
        void fetchPage(1, controller.signal);
        return () => controller.abort();
    }, [query]);

    useEffect(() => {
        const el = sentinelRef.current;
        if (!el || !hasMore) return;
        const observer = new IntersectionObserver(
            (entries) => {
                if (entries[0].isIntersecting) {
                    abortRef.current?.abort();
                    const controller = new AbortController();
                    abortRef.current = controller;
                    void fetchPage(pageRef.current + 1, controller.signal);
                }
            },
            { rootMargin: '0px 0px 20% 0px' },
        );
        observer.observe(el);
        return () => observer.disconnect();
        // Observe again after each page, as nothing fires while the sentinel stays in view
    }, [hasMore, items]);

    return { items, loading, hasMore, sentinelRef, setItems };
}
