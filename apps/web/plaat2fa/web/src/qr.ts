/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import jsQR from 'jsqr';

const canvas = document.createElement('canvas');
const context = canvas.getContext('2d', { willReadFrequently: true })!;

// Decode a QR code from a video frame or image, returns null when there is none
export function decodeQr(source: CanvasImageSource, width: number, height: number): string | null {
    if (width === 0 || height === 0) return null;
    canvas.width = width;
    canvas.height = height;
    context.drawImage(source, 0, 0, width, height);
    const image = context.getImageData(0, 0, width, height);
    return jsQR(image.data, width, height)?.data ?? null;
}

export async function decodeQrFile(file: File): Promise<string | null> {
    const bitmap = await createImageBitmap(file);
    const result = decodeQr(bitmap, bitmap.width, bitmap.height);
    bitmap.close();
    return result;
}
