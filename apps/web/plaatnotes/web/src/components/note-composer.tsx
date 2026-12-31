/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { FormatListChecksIcon, PinIcon, showToast, useClickOutside } from 'plaatui';
import { useLayoutEffect, useRef, useState } from 'preact/hooks';
import { type Note, type NoteColor } from '../../src-gen/api.ts';
import { t } from '../services/i18n.service.ts';
import { createNote } from '../services/notes.service.ts';
import { ColorPicker } from './color-picker.tsx';
import './note-composer.css';

// The bar above the notes to quickly take a note, it is saved when it closes
export function NoteComposer({ onCreate }: { onCreate: (note: Note) => void }) {
    const [open, setOpen] = useState(false);
    const [title, setTitle] = useState('');
    const [body, setBody] = useState('');
    const [color, setColor] = useState<NoteColor>('default');
    const [isPinned, setIsPinned] = useState(false);
    const bodyRef = useRef<HTMLTextAreaElement>(null);
    const ref = useClickOutside<HTMLDivElement>(open, () => void close());

    // The text area grows with its text
    useLayoutEffect(() => {
        const el = bodyRef.current;
        if (!el) return;
        el.style.height = 'auto';
        el.style.height = `${el.scrollHeight}px`;
    }, [body, open]);

    function start(initialBody = '') {
        setBody(initialBody);
        setOpen(true);
        requestAnimationFrame(() => {
            const el = bodyRef.current;
            if (!el) return;
            el.focus();
            el.selectionStart = el.selectionEnd = el.value.length;
        });
    }

    async function close() {
        const noteTitle = title.trim();
        const noteBody = body.replace(/^\s*[-*+]\s+\[ \]\s*$/gm, '').trim();
        setOpen(false);
        setTitle('');
        setBody('');
        setColor('default');
        setIsPinned(false);
        if (!noteTitle && !noteBody) return;
        // A note needs a body, a note with only a title gets it as body
        const note = await createNote({
            title: noteBody ? noteTitle || undefined : undefined,
            body: noteBody || noteTitle,
            color,
            isPinned,
        });
        if (note) onCreate(note);
        else showToast(t('composer.error'), { error: true });
    }

    function handleKeyDown(event: KeyboardEvent) {
        if (event.key === 'Escape') {
            event.preventDefault();
            void close();
            return;
        }
        // Enter on a checklist item starts the next item
        const el = bodyRef.current;
        if (event.key === 'Enter' && !event.shiftKey && el && event.target === el) {
            const lineStart = el.value.lastIndexOf('\n', el.selectionStart - 1) + 1;
            const line = el.value.slice(lineStart, el.selectionStart);
            const match = /^(\s*[-*+]\s+)\[[ xX]\]\s?/.exec(line);
            if (!match) return;
            event.preventDefault();
            const insert = line.length === match[0].length ? null : `\n${match[1]}[ ] `;
            const value =
                insert === null
                    ? el.value.slice(0, lineStart) + el.value.slice(el.selectionStart)
                    : el.value.slice(0, el.selectionStart) + insert + el.value.slice(el.selectionEnd);
            const cursor = insert === null ? lineStart : el.selectionStart + insert.length;
            // Set at once, so text typed right after lands behind the new item
            el.value = value;
            el.selectionStart = el.selectionEnd = cursor;
            setBody(value);
        }
    }

    if (!open) {
        return (
            <div class="note-composer is-collapsed">
                <button type="button" class="note-composer-placeholder" onClick={() => start()}>
                    {t('composer.placeholder')}
                </button>
                <button
                    type="button"
                    class="note-action"
                    title={t('composer.checklist')}
                    onClick={() => start('- [ ] ')}
                >
                    <FormatListChecksIcon class="is-md" />
                </button>
            </div>
        );
    }

    return (
        <div ref={ref} class={`note-composer is-note-${color}`} onKeyDown={handleKeyDown}>
            <div class="note-composer-header">
                <input
                    class="note-composer-title"
                    type="text"
                    placeholder={t('notes_create.title_placeholder')}
                    value={title}
                    onInput={(e) => setTitle((e.target as HTMLInputElement).value)}
                />
                <button
                    type="button"
                    class={`note-action${isPinned ? ' is-pinned' : ''}`}
                    title={isPinned ? t('note.unpin') : t('note.pin')}
                    aria-pressed={isPinned}
                    onClick={() => setIsPinned(!isPinned)}
                >
                    <PinIcon class="is-sm" />
                </button>
            </div>
            <textarea
                ref={bodyRef}
                class="note-composer-body"
                rows={1}
                placeholder={t('composer.placeholder')}
                value={body}
                onInput={(e) => setBody((e.target as HTMLTextAreaElement).value)}
            />
            <div class="note-composer-footer">
                <ColorPicker value={color} onChange={setColor} class="note-action is-hover-neutral" />
                <button
                    type="button"
                    class="note-action"
                    title={t('composer.checklist')}
                    onClick={() => start(body ? `${body.replace(/\n*$/, '')}\n- [ ] ` : '- [ ] ')}
                >
                    <FormatListChecksIcon class="is-sm" />
                </button>
                <div class="spacer" />
                <button type="button" class="note-composer-close" onClick={() => void close()}>
                    {t('composer.close')}
                </button>
            </div>
        </div>
    );
}
