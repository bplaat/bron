/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { Card } from 'plaatui';
import { type ComponentChildren } from 'preact';
import { type NoteColor } from '../../src-gen/api.ts';
import { RichEditor } from './rich-editor.tsx';
import './note-editor-card.css';
import './note-theme.css';

interface NoteEditorCardProps {
    color: NoteColor;
    title: string;
    onTitleInput: (title: string) => void;
    titlePlaceholder: string;
    body: string;
    onBodyInput: (body: string) => void;
    bodyPlaceholder: string;
    footer: ComponentChildren;
    autoFocus?: boolean;
}

export function NoteEditorCard({
    color,
    title,
    onTitleInput,
    titlePlaceholder,
    body,
    onBodyInput,
    bodyPlaceholder,
    footer,
    autoFocus,
}: NoteEditorCardProps) {
    return (
        <Card class={`note-editor is-note-${color}`} padded={false}>
            <div class="note-editor-header">
                <input
                    class="note-title-input"
                    type="text"
                    placeholder={titlePlaceholder}
                    value={title}
                    onInput={(e) => onTitleInput((e.target as HTMLInputElement).value)}
                />
            </div>
            <RichEditor value={body} onInput={onBodyInput} placeholder={bodyPlaceholder} autoFocus={autoFocus} />
            <div class="note-editor-footer">{footer}</div>
        </Card>
    );
}
