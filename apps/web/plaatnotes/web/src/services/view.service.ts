/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { effect, signal } from '@preact/signals';

export type NoteView = 'grid' | 'list';

// Notes are shown as a grid of cards or as a single list, remembered in this browser
export const $noteView = signal<NoteView>(localStorage.getItem('note-view') === 'list' ? 'list' : 'grid');

effect(() => localStorage.setItem('note-view', $noteView.value));
