/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// A Markdown task list item like `- [x] Milk`
const CHECKLIST_ITEM = /^(\s*[-*+]\s+)\[([ xX])\]\s?(.*)$/;

export interface ChecklistItem {
    checked: boolean;
    text: string;
}

// The checklist item of a line, or null for another line
export function parseChecklistItem(line: string): ChecklistItem | null {
    const match = CHECKLIST_ITEM.exec(line);
    return match ? { checked: match[2] !== ' ', text: match[3] } : null;
}

// The body with the checklist item on the line flipped
export function toggleChecklistLine(body: string, lineIndex: number): string {
    const lines = body.split('\n');
    const match = CHECKLIST_ITEM.exec(lines[lineIndex] ?? '');
    if (!match) return body;
    lines[lineIndex] = `${match[1]}[${match[2] === ' ' ? 'x' : ' '}] ${match[3]}`;
    return lines.join('\n');
}
