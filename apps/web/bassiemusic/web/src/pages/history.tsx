/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { type Play } from '../../src-gen/api.ts';
import { ListState } from '../components/card-list.tsx';
import { HistoryIcon } from '../components/icons.tsx';
import { PageHeader } from '../components/page-header.tsx';
import { playFromList } from '../components/simple-track-list.tsx';
import { TrackList } from '../components/track-list.tsx';
import { useInfiniteList } from '../hooks/use-infinite-list.ts';
import { usePageTitle } from '../navigation.ts';
import { t } from '../services/i18n.service.ts';
import { $authUser } from '../services/session.service.ts';

export function HistoryPage() {
    usePageTitle(t('nav.history'));
    const list = useInfiniteList<Play>(`/api/users/${$authUser.value!.id}/plays?limit=100`);
    const { items } = list;
    return (
        <>
            <PageHeader title={t('nav.history')} />
            {items.length > 0 && (
                <TrackList
                    label={t('nav.history')}
                    variant="history"
                    count={items.length}
                    row={(index) => ({ key: items[index].id, ...items[index] })}
                    onPlay={(index) =>
                        playFromList(
                            items.map(({ track }) => track),
                            index,
                        )
                    }
                />
            )}
            <ListState list={list} icon={HistoryIcon} empty={t('history.empty')} />
        </>
    );
}
