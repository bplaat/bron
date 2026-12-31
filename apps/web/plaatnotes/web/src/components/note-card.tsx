/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import {
    CheckboxBlankOutlineIcon,
    CheckboxMarkedOutlineIcon,
    DeleteIcon,
    DeleteOutlineIcon,
    PackageDownIcon,
    PackageUpIcon,
    PinIcon,
    RestoreIcon,
} from 'plaatui';
import { Link } from 'wouter-preact';
import { type Note, type NoteColor } from '../../src-gen/api.ts';
import { parseChecklistItem, toggleChecklistLine } from '../services/checklist.ts';
import { t } from '../services/i18n.service.ts';
import { ColorPicker } from './color-picker.tsx';
import './note-card.css';
import './note-theme.css';

// The most lines of a note that its card shows
const PREVIEW_LINES = 10;

// Icon button for use on colored card backgrounds - uses semi-transparent hover overlay
function NoteIconButton({ class: extraClass, ...props }: preact.JSX.IntrinsicElements['button']) {
    return <button type="button" {...props} class={extraClass ? `note-action ${extraClass}` : 'note-action'} />;
}

export interface NoteCardActions {
    onPin?: (note: Note) => void;
    onColor?: (note: Note, color: NoteColor) => void;
    onToggleItem?: (note: Note, body: string) => void;
    onArchive?: (note: Note) => void;
    onUnarchive?: (note: Note) => void;
    onTrash?: (note: Note) => void;
    onRestore?: (note: Note) => void;
    onDeleteForever?: (note: Note) => void;
}

interface NoteCardProps extends NoteCardActions {
    note: Note;
    draggable?: boolean;
}

function stripMarkdown(text: string): string {
    return text
        .replace(/<[^>]*>/g, '') // strip HTML tags (e.g. <br>, <u>)
        .replace(/^#{1,6}\s+/gm, '') // headings
        .replace(/\*\*(.+?)\*\*/g, '$1') // bold
        .replace(/\*(.+?)\*/g, '$1') // italic
        .replace(/__(.+?)__/g, '$1') // bold alt
        .replace(/_(.+?)_/g, '$1') // italic alt
        .replace(/~~(.+?)~~/g, '$1') // strikethrough
        .replace(/`(.+?)`/g, '$1') // inline code
        .replace(/^\s*[-*+]\s+/gm, '') // unordered list bullets
        .replace(/^\s*\d+\.\s+/gm, '') // ordered list numbers
        .replace(/^\s*>\s*/gm, '') // blockquotes
        .replace(/^---+$/gm, '') // horizontal rules
        .replace(/\\([\\`*_{}[\]()#+\-.!<&])/g, '$1') // escapes
        .replace(/\[(.+?)\]\(.+?\)/g, '$1'); // links
}

// The lines of the body that the card shows, with the index of each line in the body
function previewLines(body: string, skipHeading: boolean): { index: number; line: string }[] {
    const withoutCode = body.replace(/`{3}[\s\S]*?`{3}/g, (code) => code.replace(/[^\n]/g, ''));
    const lines = withoutCode
        .split('\n')
        .map((line, index) => ({ index, line }))
        .filter(({ line }) => line.trim() && stripMarkdown(line).trim());
    return lines.slice(skipHeading ? 1 : 0, PREVIEW_LINES + (skipHeading ? 1 : 0));
}

export function NoteCard({ note, draggable: isDraggable, ...actions }: NoteCardProps) {
    const { onPin, onColor, onToggleItem, onArchive, onUnarchive, onTrash, onRestore, onDeleteForever } = actions;
    const firstLine = note.body.split('\n').find((line) => line.trim()) ?? '';
    const headingTitle = !note.title && /^#{1,6}\s/.test(firstLine);
    const title = note.title || (headingTitle ? stripMarkdown(firstLine) : null);
    const lines = previewLines(note.body, headingTitle);

    function act(e: MouseEvent, cb?: () => void) {
        e.preventDefault();
        e.stopPropagation();
        cb?.();
    }

    return (
        <Link
            href={`/notes/${note.id}`}
            class={`note is-note-${note.color}${isDraggable ? ' is-draggable' : ''}`}
            data-testid="note-card"
        >
            {title && <p class="note-title">{title}</p>}
            {lines.length > 0 && (
                <div class="note-snippet">
                    {lines.map(({ index, line }) => {
                        const item = parseChecklistItem(line);
                        if (!item) {
                            return (
                                <p key={index} class="note-line">
                                    {stripMarkdown(line)}
                                </p>
                            );
                        }
                        const Checkbox = item.checked ? CheckboxMarkedOutlineIcon : CheckboxBlankOutlineIcon;
                        return (
                            <p key={index} class={`note-line is-item${item.checked ? ' is-checked' : ''}`}>
                                <button
                                    type="button"
                                    class="note-item-checkbox"
                                    role="checkbox"
                                    aria-checked={item.checked}
                                    disabled={!onToggleItem}
                                    onClick={(e) =>
                                        act(e, () => onToggleItem?.(note, toggleChecklistLine(note.body, index)))
                                    }
                                >
                                    <Checkbox class="is-sm" />
                                </button>
                                <span>{stripMarkdown(item.text)}</span>
                            </p>
                        );
                    })}
                </div>
            )}

            <div class="note-actions">
                {onPin && (
                    <NoteIconButton
                        class={note.isPinned ? 'is-pinned' : ''}
                        title={note.isPinned ? t('note.unpin') : t('note.pin')}
                        onClick={(e) => act(e, () => onPin(note))}
                    >
                        <PinIcon class="is-sm" />
                    </NoteIconButton>
                )}
                {onColor && (
                    <ColorPicker
                        value={note.color}
                        onChange={(color) => onColor(note, color)}
                        class="note-action is-hover-neutral"
                    />
                )}
                {onArchive && (
                    <NoteIconButton
                        class="is-hover-neutral"
                        title={t('note.archive')}
                        onClick={(e) => act(e, () => onArchive(note))}
                    >
                        <PackageDownIcon class="is-sm" />
                    </NoteIconButton>
                )}
                {onUnarchive && (
                    <NoteIconButton
                        class="is-hover-neutral"
                        title={t('note.unarchive')}
                        onClick={(e) => act(e, () => onUnarchive(note))}
                    >
                        <PackageUpIcon class="is-sm" />
                    </NoteIconButton>
                )}
                {onRestore && (
                    <NoteIconButton
                        class="is-hover-success"
                        title={t('note.restore')}
                        onClick={(e) => act(e, () => onRestore(note))}
                    >
                        <RestoreIcon class="is-sm" />
                    </NoteIconButton>
                )}
                {onTrash && (
                    <NoteIconButton
                        class="is-hover-danger"
                        title={t('note.trash')}
                        onClick={(e) => act(e, () => onTrash(note))}
                    >
                        <DeleteIcon class="is-sm" />
                    </NoteIconButton>
                )}
                {onDeleteForever && (
                    <NoteIconButton
                        class="is-hover-danger"
                        title={t('note.delete_forever')}
                        onClick={(e) => act(e, () => onDeleteForever(note))}
                    >
                        <DeleteOutlineIcon class="is-sm" />
                    </NoteIconButton>
                )}
            </div>
        </Link>
    );
}
