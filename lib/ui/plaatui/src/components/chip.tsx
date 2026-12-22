/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { type JSX } from 'preact/jsx-runtime';
import { cx } from '../utils.ts';
import './chip.css';

export function ChipGroup({ class: extraClass, ...props }: JSX.IntrinsicElements['div']) {
    return <div role="group" {...props} class={cx('chip-group', extraClass)} />;
}

export type ChipProps = JSX.IntrinsicElements['button'] & { active?: boolean };

export function Chip({ active = false, class: extraClass, ...props }: ChipProps) {
    return (
        <button type="button" aria-pressed={active} {...props} class={cx('chip', active && 'is-active', extraClass)} />
    );
}
