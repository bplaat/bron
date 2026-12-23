/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { useRef } from 'preact/hooks';
import { type Note } from '../../src-gen/api.ts';
import { reorderNotes } from '../services/notes.service.ts';
import { NoteCard } from './note-card.tsx';
import './note-grid.css';

interface DraggableNoteGridProps {
    notes: Note[];
    reorderEndpoint: string;
    onReorder: (notes: Note[]) => void;
    onPin?: (note: Note) => void;
    onArchive?: (note: Note) => void;
    onUnarchive?: (note: Note) => void;
    onTrash?: (note: Note) => void;
}

export function DraggableNoteGrid({
    notes,
    reorderEndpoint,
    onReorder,
    onPin,
    onArchive,
    onUnarchive,
    onTrash,
}: DraggableNoteGridProps) {
    const dragId = useRef<string | null>(null);
    const dragOverId = useRef<string | null>(null);

    function handleDragStart(e: DragEvent, note: Note) {
        dragId.current = note.id;
        if (e.dataTransfer) {
            e.dataTransfer.effectAllowed = 'move';
            e.dataTransfer.setData('text/plain', note.id);
        }
    }

    function handleDragOver(e: DragEvent, note: Note) {
        e.preventDefault();
        if (e.dataTransfer) e.dataTransfer.dropEffect = 'move';
        dragOverId.current = note.id;
    }

    async function handleDrop(e: DragEvent) {
        e.preventDefault();
        const fromId = dragId.current;
        const toId = dragOverId.current;
        dragId.current = null;
        dragOverId.current = null;
        if (!fromId || !toId || fromId === toId) return;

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
        <div class="note-grid">
            {notes.map((note) => (
                <div
                    key={note.id}
                    draggable
                    onDragStart={(e) => handleDragStart(e, note)}
                    onDragOver={(e) => handleDragOver(e, note)}
                    onDrop={handleDrop}
                >
                    <NoteCard
                        note={note}
                        draggable
                        onPin={onPin}
                        onArchive={onArchive}
                        onUnarchive={onUnarchive}
                        onTrash={onTrash}
                    />
                </div>
            ))}
        </div>
    );
}
