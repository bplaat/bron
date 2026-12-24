/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { type ComponentType } from 'preact';
import { type InfiniteList } from '../hooks/use-infinite-list.ts';
import { CardGrid } from './cards.tsx';
import { type AlertIcon } from './icons.tsx';
import { Empty, Loading, LoadError } from './states.tsx';

interface CardListProps<T> {
    list: InfiniteList<T>;
    card: ComponentType<{ item: T }>;
    icon: typeof AlertIcon;
    empty: string;
}

export function CardList<T extends { id: string }>({ list, card: Card, icon, empty }: CardListProps<T>) {
    return (
        <>
            {list.items.length > 0 && (
                <CardGrid>
                    {list.items.map((item) => (
                        <Card key={item.id} item={item} />
                    ))}
                </CardGrid>
            )}
            <ListState list={list} icon={icon} empty={empty} />
        </>
    );
}

// The bottom of an infinite list
export function ListState<T>({ list, icon, empty }: Omit<CardListProps<T>, 'card'>) {
    if (list.error !== undefined) return <LoadError error={list.error} onRetry={list.retry} />;
    if (list.hasMore) return <div ref={list.sentinelRef} class="sentinel" />;
    if (list.loading) return <Loading />;
    return list.items.length === 0 ? <Empty icon={icon} title={empty} /> : null;
}
