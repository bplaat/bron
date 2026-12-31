/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { type ComponentChildren } from 'preact';
import { useLayoutEffect, useRef, useState } from 'preact/hooks';
import { type Note } from '../../src-gen/api.ts';
import { $noteView } from '../services/view.service.ts';
import './note-grid.css';

// The narrowest a column of cards gets
const COLUMN_MIN_WIDTH = 240;
const MAX_COLUMNS = 5;

// Notes in columns of cards, in reading order from left to right like a masonry grid
export function NoteGrid({ notes, children }: { notes: Note[]; children: (note: Note) => ComponentChildren }) {
    const ref = useRef<HTMLDivElement>(null);
    const [width, setWidth] = useState(0);
    const isList = $noteView.value === 'list';

    useLayoutEffect(() => {
        const el = ref.current;
        if (!el) return;
        const observer = new ResizeObserver((entries) => setWidth(entries[0].contentRect.width));
        observer.observe(el);
        return () => observer.disconnect();
    }, []);

    const count = isList ? 1 : Math.max(1, Math.min(MAX_COLUMNS, Math.floor(width / COLUMN_MIN_WIDTH)));
    const columns = Array.from({ length: count }, (_, column) =>
        notes.map((note, index) => ({ note, index })).filter(({ index }) => index % count === column),
    );

    return (
        <div ref={ref} class={`note-grid${isList ? ' is-list' : ''}`} data-testid="note-grid">
            {columns.map((column, index) => (
                <div key={index} class="note-grid-column">
                    {column.map(({ note, index }) => (
                        <div key={note.id} data-index={index}>
                            {children(note)}
                        </div>
                    ))}
                </div>
            ))}
        </div>
    );
}
