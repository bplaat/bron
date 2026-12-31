/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { EmptyState, LoadingText, PackageDownIcon, Page, SectionLabel, useInfiniteScroll } from 'plaatui';
import { useEffect, useMemo } from 'preact/hooks';
import { AppLayout } from '../components/app-layout.tsx';
import { DraggableNoteGrid } from '../components/draggable-note-grid.tsx';
import { useNoteActions } from '../hooks/use-note-actions.ts';
import { useSearchQuery } from '../hooks/use-search-query.ts';
import { t } from '../services/i18n.service.ts';
import { listArchivedNotes, sortNotes } from '../services/notes.service.ts';

export function ArchivePage() {
    const query = useSearchQuery();
    const { items, loading, hasMore, sentinelRef, setItems } = useInfiniteScroll(listArchivedNotes, query);
    const { onPin, onColor, onToggleItem, onUnarchive, onTrash } = useNoteActions([setItems], (note) =>
        note.isArchived && !note.isTrashed ? 0 : null,
    );

    useEffect(() => {
        document.title = `PlaatNotes - ${t('page.archive')}`;
    }, []);

    const notes = useMemo(() => sortNotes(items), [items]);

    return (
        <AppLayout showSearch>
            <Page>
                <SectionLabel as="h1" spaced>
                    {t('archive.heading')}
                </SectionLabel>

                {loading && items.length === 0 && <LoadingText initial>{t('archive.loading')}</LoadingText>}

                {!loading && notes.length === 0 && (
                    <EmptyState
                        icon={<PackageDownIcon class="is-huge" />}
                        message={query ? t('archive.empty_search') : t('archive.empty')}
                    />
                )}

                {notes.length > 0 && (
                    <DraggableNoteGrid
                        notes={notes}
                        reorderEndpoint="/notes/archived/reorder"
                        onReorder={setItems}
                        onPin={onPin}
                        onColor={onColor}
                        onToggleItem={onToggleItem}
                        onUnarchive={onUnarchive}
                        onTrash={onTrash}
                    />
                )}

                {hasMore && <div ref={sentinelRef} class="sentinel" />}
                {loading && items.length > 0 && <LoadingText>{t('archive.loading')}</LoadingText>}
            </Page>
        </AppLayout>
    );
}
