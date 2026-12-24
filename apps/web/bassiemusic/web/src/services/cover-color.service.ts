/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { effect } from '@preact/signals';
import { coverUrl } from './media.service.ts';
import { $track } from './player.service.ts';

const SAMPLE_SIZE = 16;
// More would be too loud behind text
const MAX_CHROMA = 0.13;

// Gives the player and the playing track the main hue of their cover, app.css sets how light it is in each theme
effect(() => {
    const coverId = $track.value?.coverId;
    if (!coverId) {
        setTint(null);
        return;
    }
    const image = new Image();
    image.src = coverUrl(coverId, 128);
    image
        .decode()
        .then(() => $track.peek()?.coverId === coverId && setTint(readColor(image)))
        .catch(() => setTint(null));
});

interface Color {
    hue: number;
    chroma: number;
}

function setTint(color: Color | null) {
    const { style } = document.documentElement;
    if (color) {
        style.setProperty('--tint-hue', color.hue.toFixed(1));
        style.setProperty('--tint-chroma', color.chroma.toFixed(3));
    } else {
        style.removeProperty('--tint-hue');
        style.removeProperty('--tint-chroma');
    }
}

// The average in the OKLab color space, where the colorful pixels count more than the grey ones
function readColor(image: HTMLImageElement): Color {
    const canvas = document.createElement('canvas');
    canvas.width = canvas.height = SAMPLE_SIZE;
    const context = canvas.getContext('2d')!;
    context.drawImage(image, 0, 0, SAMPLE_SIZE, SAMPLE_SIZE);
    const { data } = context.getImageData(0, 0, SAMPLE_SIZE, SAMPLE_SIZE);
    let sumA = 0;
    let sumB = 0;
    let sum = 0;
    for (let i = 0; i < data.length; i += 4) {
        const [red, green, blue] = [data[i], data[i + 1], data[i + 2]].map((value) => (value / 255) ** 2.2);
        const l = Math.cbrt(0.4122 * red + 0.5363 * green + 0.0515 * blue);
        const m = Math.cbrt(0.2119 * red + 0.6807 * green + 0.1074 * blue);
        const s = Math.cbrt(0.0883 * red + 0.2817 * green + 0.63 * blue);
        const a = 1.978 * l - 2.4286 * m + 0.4506 * s;
        const b = 0.026 * l + 0.7828 * m - 0.8087 * s;
        const weight = Math.hypot(a, b);
        sumA += a * weight;
        sumB += b * weight;
        sum += weight;
    }
    if (sum === 0) return { hue: 0, chroma: 0 };
    return {
        hue: ((Math.atan2(sumB, sumA) * 180) / Math.PI + 360) % 360,
        chroma: Math.min(MAX_CHROMA, Math.hypot(sumA, sumB) / sum),
    };
}
