/*
 * Copyright (c) 2025-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { EmptyState, Fab, LoadingText, Page, PlusIcon, SectionLabel, TextBoxIcon, useInfiniteScroll } from 'plaatui';
import { useEffect, useMemo } from 'preact/hooks';
import { useLocation } from 'wouter-preact';
import { AppLayout } from '../components/app-layout.tsx';
import { DraggableNoteGrid } from '../components/draggable-note-grid.tsx';
import { NoteComposer } from '../components/note-composer.tsx';
import { useNoteActions } from '../hooks/use-note-actions.ts';
import { useSearchQuery } from '../hooks/use-search-query.ts';
import { t } from '../services/i18n.service.ts';
import { listNotes, listPinnedNotes, sortNotes } from '../services/notes.service.ts';

export function Home() {
    const query = useSearchQuery();
    const [, navigate] = useLocation();
    const pinned = useInfiniteScroll(listPinnedNotes, query);
    const others = useInfiniteScroll(listNotes, query);
    const { onPin, onColor, onToggleItem, onArchive, onTrash } = useNoteActions(
        [pinned.setItems, others.setItems],
        (note) => (note.isArchived || note.isTrashed ? null : note.isPinned ? 0 : 1),
    );
    const actions = { onPin, onColor, onToggleItem, onArchive, onTrash };

    useEffect(() => {
        document.title = 'PlaatNotes';
    }, []);

    const pinnedNotes = useMemo(() => sortNotes(pinned.items), [pinned.items]);
    const otherNotes = useMemo(() => sortNotes(others.items), [others.items]);
    const initialLoading = pinned.loading && pinned.items.length === 0 && others.loading && others.items.length === 0;
    const isEmpty = !pinned.loading && !others.loading && pinned.items.length === 0 && others.items.length === 0;

    return (
        <AppLayout showSearch>
            <Page>
                {!query && (
                    <NoteComposer
                        onCreate={(note) => (note.isPinned ? pinned.setItems : others.setItems)((ns) => [note, ...ns])}
                    />
                )}

                {initialLoading && <LoadingText initial>{t('home.loading')}</LoadingText>}

                {isEmpty && (
                    <EmptyState
                        icon={<TextBoxIcon class="is-huge" />}
                        message={query ? t('home.empty_search') : t('home.empty')}
                    />
                )}

                {pinnedNotes.length > 0 && (
                    <section class="note-section">
                        <SectionLabel>{t('home.pinned')}</SectionLabel>
                        <DraggableNoteGrid
                            notes={pinnedNotes}
                            reorderEndpoint="/notes/pinned/reorder"
                            onReorder={pinned.setItems}
                            {...actions}
                        />
                        {pinned.hasMore && <div ref={pinned.sentinelRef} class="sentinel" />}
                        {pinned.loading && pinned.items.length > 0 && <LoadingText>{t('home.loading')}</LoadingText>}
                    </section>
                )}

                {otherNotes.length > 0 && (
                    <section>
                        {pinnedNotes.length > 0 && <SectionLabel>{t('home.other')}</SectionLabel>}
                        <DraggableNoteGrid
                            notes={otherNotes}
                            reorderEndpoint="/notes/reorder"
                            onReorder={others.setItems}
                            {...actions}
                        />
                    </section>
                )}

                {/* The other notes load after all pinned notes */}
                {!pinned.hasMore && others.hasMore && <div ref={others.sentinelRef} class="sentinel" />}
                {others.loading && others.items.length > 0 && <LoadingText>{t('home.loading')}</LoadingText>}
            </Page>

            <Fab onClick={() => navigate('/notes/create')} title={t('home.create')}>
                <PlusIcon class="is-xl" />
            </Fab>
        </AppLayout>
    );
}
