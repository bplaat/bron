/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { useMemo } from 'preact/hooks';
import qrcode from 'qrcode-generator';
import './qr-code.css';

// A QR code drawn as SVG path, so the page needs no inline styles or scripts
export function QrCode({ value, label }: { value: string; label: string }) {
    const { size, path } = useMemo(() => {
        const qr = qrcode(0, 'M');
        qr.addData(value);
        qr.make();
        const count = qr.getModuleCount();
        let path = '';
        for (let row = 0; row < count; row++) {
            for (let col = 0; col < count; col++) {
                if (qr.isDark(row, col)) path += `M${col + 2},${row + 2}h1v1h-1z`;
            }
        }
        return { size: count + 4, path };
    }, [value]);

    return (
        <svg class="qr-code" viewBox={`0 0 ${size} ${size}`} role="img" aria-label={label}>
            <rect width={size} height={size} fill="#fff" />
            <path d={path} fill="#000" />
        </svg>
    );
}
