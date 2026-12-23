/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import {
    ConfirmDialog,
    DangerTextButton,
    DeleteOutlineIcon,
    EmptyState,
    LoadingText,
    Page,
    SectionLabel,
    useInfiniteScroll,
} from 'plaatui';
import { useEffect, useState } from 'preact/hooks';
import { type Note } from '../../src-gen/api.ts';
import { AppLayout } from '../components/app-layout.tsx';
import { NoteCard } from '../components/note-card.tsx';
import { useSearchQuery } from '../hooks/use-search-query.ts';
import { t } from '../services/i18n.service.ts';
import { clearTrashedNotes, deleteNote, listTrashedNotes, updateNote } from '../services/notes.service.ts';
import '../components/note-grid.css';
import './trash.css';

type ConfirmAction = { kind: 'delete'; note: Note } | { kind: 'empty' } | null;

export function TrashPage() {
    const query = useSearchQuery();
    const {
        items: notes,
        loading,
        hasMore,
        sentinelRef,
        setItems: setNotes,
    } = useInfiniteScroll(listTrashedNotes, query);
    const [confirmAction, setConfirmAction] = useState<ConfirmAction>(null);

    useEffect(() => {
        document.title = `PlaatNotes - ${t('page.trash')}`;
    }, []);

    async function handleRestore(note: Note) {
        if (await updateNote(note, { isTrashed: false })) setNotes((ns) => ns.filter((n) => n.id !== note.id));
    }

    function handleDeleteForever(note: Note) {
        setConfirmAction({ kind: 'delete', note });
    }

    function handleEmptyTrash() {
        setConfirmAction({ kind: 'empty' });
    }

    async function doConfirm() {
        if (confirmAction?.kind === 'delete') {
            if (await deleteNote(confirmAction.note.id))
                setNotes((ns) => ns.filter((n) => n.id !== confirmAction.note.id));
        } else if (confirmAction?.kind === 'empty') {
            if (await clearTrashedNotes()) setNotes([]);
        }
        setConfirmAction(null);
    }

    return (
        <>
            <AppLayout showSearch>
                <Page>
                    <div class="toolbar is-relative">
                        <SectionLabel as="h1" spaced>
                            {t('trash.heading')}
                        </SectionLabel>
                        {notes.length > 0 && (
                            <DangerTextButton onClick={handleEmptyTrash} class="empty-trash-btn">
                                <DeleteOutlineIcon class="is-sm" />
                                {t('trash.empty_btn')}
                            </DangerTextButton>
                        )}
                    </div>

                    {!loading && notes.length > 0 && <p class="hint-text">{t('trash.hint')}</p>}

                    {loading && notes.length === 0 && <LoadingText initial>{t('trash.loading')}</LoadingText>}

                    {!loading && notes.length === 0 && (
                        <EmptyState
                            icon={<DeleteOutlineIcon class="is-huge" />}
                            message={query ? t('trash.empty_search') : t('trash.empty')}
                        />
                    )}

                    {notes.length > 0 && (
                        <div class="note-grid">
                            {notes.map((note) => (
                                <NoteCard
                                    key={note.id}
                                    note={note}
                                    onRestore={handleRestore}
                                    onDeleteForever={handleDeleteForever}
                                />
                            ))}
                        </div>
                    )}

                    {hasMore && <div ref={sentinelRef} class="sentinel" />}
                    {loading && notes.length > 0 && <LoadingText>{t('trash.loading')}</LoadingText>}
                </Page>
            </AppLayout>

            {confirmAction && (
                <ConfirmDialog
                    title={confirmAction.kind === 'delete' ? t('note.delete_forever') : t('trash.empty_btn')}
                    message={confirmAction.kind === 'delete' ? t('trash.confirm_delete') : t('trash.confirm_empty')}
                    confirmLabel={confirmAction.kind === 'delete' ? t('note.delete_forever') : t('trash.empty_btn')}
                    cancelLabel={t('dialog.cancel')}
                    closeLabel={t('dialog.close')}
                    onConfirm={doConfirm}
                    onClose={() => setConfirmAction(null)}
                />
            )}
        </>
    );
}
