/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { useState } from 'preact/hooks';
import { coverUrl } from '../services/media.service.ts';
import { cx } from '../utils.ts';

interface CoverProps {
    coverId?: string;
    size: 128 | 512;
    fallback?: 'album' | 'artist';
    alt?: string;
    eager?: boolean;
    class?: string;
}

// The place of a cover always has its size, so nothing jumps when it loads
export function Cover({ coverId, size, fallback = 'album', alt = '', eager, class: className }: CoverProps) {
    const [failedId, setFailedId] = useState<string>();
    return (
        <img
            class={cx('cover', className)}
            src={coverId && coverId !== failedId ? coverUrl(coverId, size) : `/assets/${fallback}-default.svg`}
            alt={alt}
            width={size}
            height={size}
            loading={eager ? 'eager' : 'lazy'}
            decoding="async"
            draggable={false}
            onError={() => setFailedId(coverId)}
        />
    );
}

// The covers of a playlist, four of them together when there are enough
export function CoverCollage({ coverIds, eager }: { coverIds: string[]; eager?: boolean }) {
    if (coverIds.length < 4) return <Cover coverId={coverIds[0]} size={512} eager={eager} />;
    return (
        <div class="cover cover-collage">
            {coverIds.slice(0, 4).map((coverId) => (
                <Cover key={coverId} coverId={coverId} size={512} eager={eager} />
            ))}
        </div>
    );
}
