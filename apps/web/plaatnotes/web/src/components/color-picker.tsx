/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { CheckIcon, PaletteSwatchIcon, useClickOutside } from 'plaatui';
import { useState } from 'preact/hooks';
import { type NoteColor } from '../../src-gen/api.ts';
import { t } from '../services/i18n.service.ts';
import './color-picker.css';
import './note-theme.css';

export const NOTE_COLORS: NoteColor[] = [
    'default',
    'red',
    'orange',
    'yellow',
    'green',
    'teal',
    'blue',
    'purple',
    'pink',
    'brown',
    'gray',
];

// A button that opens a row of note colors
export function ColorPicker({
    value,
    onChange,
    class: buttonClass,
    iconClass = 'is-sm',
}: {
    value: NoteColor;
    onChange: (color: NoteColor) => void;
    class?: string;
    iconClass?: string;
}) {
    const [open, setOpen] = useState(false);
    const ref = useClickOutside<HTMLDivElement>(open, () => setOpen(false));

    return (
        <div class="color-picker" ref={ref}>
            <button
                type="button"
                class={buttonClass}
                title={t('note.color')}
                aria-expanded={open}
                onClick={(event) => {
                    event.preventDefault();
                    event.stopPropagation();
                    setOpen(!open);
                }}
            >
                <PaletteSwatchIcon class={iconClass} />
            </button>
            {open && (
                <div
                    class="color-picker-menu"
                    role="listbox"
                    onClick={(event) => {
                        event.preventDefault();
                        event.stopPropagation();
                    }}
                >
                    {NOTE_COLORS.map((color) => (
                        <button
                            key={color}
                            type="button"
                            role="option"
                            aria-selected={color === value}
                            class={`color-picker-swatch is-note-${color}`}
                            title={t(`note.color_${color}`)}
                            onClick={() => {
                                onChange(color);
                                setOpen(false);
                            }}
                        >
                            {color === value && <CheckIcon class="is-sm" />}
                        </button>
                    ))}
                </div>
            )}
        </div>
    );
}
