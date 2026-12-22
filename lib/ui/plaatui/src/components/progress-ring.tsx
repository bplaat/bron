/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { type JSX } from 'preact/jsx-runtime';
import { cx } from '../utils.ts';
import './progress-ring.css';

const RADIUS = 10;
const CIRCUMFERENCE = 2 * Math.PI * RADIUS;

export type ProgressRingProps = Omit<JSX.IntrinsicElements['svg'], 'value'> & {
    // Remaining part of the ring, from 0 to 1
    value: number;
    // Shows the ring in the danger color, e.g. when a countdown almost ends
    warning?: boolean;
};

export function ProgressRing({ value, warning = false, title, class: extraClass, ...props }: ProgressRingProps) {
    const clamped = Math.min(Math.max(value, 0), 1);
    return (
        <svg
            role="progressbar"
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={Math.round(clamped * 100)}
            {...props}
            class={cx('progress-ring', warning && 'is-warning', extraClass)}
            viewBox="0 0 24 24"
        >
            {/* SVG elements show a title child as tooltip, not a title attribute */}
            {title && <title>{title}</title>}
            <circle class="progress-ring-track" cx="12" cy="12" r={RADIUS} />
            <circle
                class="progress-ring-value"
                cx="12"
                cy="12"
                r={RADIUS}
                stroke-dasharray={CIRCUMFERENCE}
                stroke-dashoffset={CIRCUMFERENCE * (1 - clamped)}
            />
        </svg>
    );
}
