/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { useRef } from 'preact/hooks';
import { type Note } from '../../src-gen/api.ts';
import { reorderNotes } from '../services/notes.service.ts';
import { NoteCard, type NoteCardActions } from './note-card.tsx';
import { NoteGrid } from './note-grid.tsx';

interface DraggableNoteGridProps extends NoteCardActions {
    notes: Note[];
    reorderEndpoint: string;
    onReorder: (notes: Note[]) => void;
}

export function DraggableNoteGrid({ notes, reorderEndpoint, onReorder, ...actions }: DraggableNoteGridProps) {
    const dragId = useRef<string | null>(null);

    async function handleDrop(e: DragEvent, toId: string) {
        e.preventDefault();
        const fromId = dragId.current;
        dragId.current = null;
        if (!fromId || fromId === toId) return;

        const fromIdx = notes.findIndex((n) => n.id === fromId);
        const toIdx = notes.findIndex((n) => n.id === toId);
        if (fromIdx === -1 || toIdx === -1) return;

        const reordered = [...notes];
        const [moved] = reordered.splice(fromIdx, 1);
        reordered.splice(toIdx, 0, moved);

        // Assign new positions and optimistically update
        const updated = reordered.map((n, i) => ({ ...n, position: i }));
        onReorder(updated);
        try {
            await reorderNotes(
                updated.map((n) => n.id),
                reorderEndpoint,
            );
        } catch {
            // Revert to original order on failure
            onReorder(notes);
        }
    }

    return (
        <NoteGrid notes={notes}>
            {(note) => (
                <div
                    key={note.id}
                    draggable
                    onDragStart={(e) => {
                        dragId.current = note.id;
                        if (e.dataTransfer) {
                            e.dataTransfer.effectAllowed = 'move';
                            e.dataTransfer.setData('text/plain', note.id);
                        }
                    }}
                    onDragOver={(e) => {
                        // Only notes of this grid can be dropped here
                        if (!dragId.current) return;
                        e.preventDefault();
                        if (e.dataTransfer) e.dataTransfer.dropEffect = 'move';
                    }}
                    onDrop={(e) => handleDrop(e, note.id)}
                >
                    <NoteCard note={note} draggable {...actions} />
                </div>
            )}
        </NoteGrid>
    );
}
