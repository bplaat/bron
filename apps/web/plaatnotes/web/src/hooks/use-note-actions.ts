/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { showToast } from 'plaatui';
import { type Note, type NoteUpdateBody } from '../../src-gen/api.ts';
import { type NoteCardActions } from '../components/note-card.tsx';
import { t } from '../services/i18n.service.ts';
import { updateNote } from '../services/notes.service.ts';

type SetNotes = (update: (notes: Note[]) => Note[]) => void;

// The note as the server stores the changes: archiving unpins and pinning unarchives
function withChanges(note: Note, changes: Partial<NoteUpdateBody>): Note {
    const changed = { ...note, ...changes, title: changes.title ?? note.title } as Note;
    if (changes.isPinned && !note.isPinned) changed.isArchived = false;
    else if (changed.isArchived) changed.isPinned = false;
    return changed;
}

// The card actions of the lists of a page. A change shows at once and is undone when saving
// fails, `sectionOf` gives the list a note belongs in or null when the page doesn't show it.
export function useNoteActions(lists: SetNotes[], sectionOf: (note: Note) => number | null): NoteCardActions {
    function show(note: Note) {
        const section = sectionOf(note);
        lists.forEach((setNotes, index) =>
            setNotes((notes) => {
                const shown = notes.some((n) => n.id === note.id);
                if (index !== section) return shown ? notes.filter((n) => n.id !== note.id) : notes;
                return shown ? notes.map((n) => (n.id === note.id ? note : n)) : [note, ...notes];
            }),
        );
    }

    async function change(note: Note, changes: Partial<NoteUpdateBody>, undoMessage?: string) {
        show(withChanges(note, changes));
        const updated = await updateNote(note, changes);
        if (!updated) {
            show(note);
            showToast(t('note.save_error'), { error: true });
            return;
        }
        show(updated);
        if (undoMessage) {
            showToast(undoMessage, {
                action: {
                    label: t('note.undo'),
                    onClick: () =>
                        void change(updated, {
                            isPinned: note.isPinned,
                            isArchived: note.isArchived,
                            isTrashed: note.isTrashed,
                        }),
                },
            });
        }
    }

    return {
        onPin: (note) => void change(note, { isPinned: !note.isPinned }),
        onColor: (note, color) => void change(note, { color }),
        onToggleItem: (note, body) => void change(note, { body }),
        onArchive: (note) => void change(note, { isArchived: true }, t('note.archived')),
        onUnarchive: (note) => void change(note, { isArchived: false }, t('note.unarchived')),
        onTrash: (note) => void change(note, { isTrashed: true }, t('note.trashed')),
        onRestore: (note) => void change(note, { isTrashed: false }, t('note.restored')),
    };
}
