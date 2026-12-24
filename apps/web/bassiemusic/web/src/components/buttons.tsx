/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { type ComponentChildren } from 'preact';
import { type Artist, type Album, type ItemType, type Playlist } from '../../src-gen/api.ts';
import { $desktop, isPinned, setPinned } from '../services/desktop.service.ts';
import { t } from '../services/i18n.service.ts';
import { isLiked, type LikeType, toggleLike } from '../services/library.service.ts';
import { isDesktop } from '../services/session.service.ts';
import { cx } from '../utils.ts';
import { type AlertIcon, HeartIcon, HeartOutlineIcon, OfflineIcon, OfflineOutlineIcon } from './icons.tsx';

interface IconButtonProps {
    icon: typeof AlertIcon;
    // The name of the button, also shown as tooltip
    label: string;
    // For a button that can be on or off
    pressed?: boolean;
    disabled?: boolean;
    class?: string;
    onClick: (event: MouseEvent) => void;
    'aria-haspopup'?: 'menu';
    children?: ComponentChildren;
}

export function IconButton({ icon: Icon, label, pressed, class: className, children, ...props }: IconButtonProps) {
    return (
        <button
            {...props}
            class={cx('button', className)}
            type="button"
            title={label}
            aria-label={label}
            aria-pressed={pressed}
        >
            <Icon />
            {children}
        </button>
    );
}

interface LikeButtonProps {
    itemType: LikeType;
    item: { id: string; liked: boolean };
    class?: string;
}

export function LikeButton({ itemType, item, class: className }: LikeButtonProps) {
    const liked = isLiked(item);
    return (
        <IconButton
            icon={liked ? HeartIcon : HeartOutlineIcon}
            label={t(liked ? 'like.remove' : 'like.add')}
            pressed={liked}
            class={cx('like-button', className)}
            onClick={() => void toggleLike(itemType, item)}
        />
    );
}

// Keeps an item offline, only in the desktop app when it is logged in to a server
export function PinButton({ itemType, item }: { itemType: ItemType; item: Artist | Album | Playlist }) {
    if (!isDesktop() || !$desktop.value?.server) return null;
    const pinned = isPinned(item);
    return (
        <IconButton
            icon={pinned ? OfflineIcon : OfflineOutlineIcon}
            label={t(pinned ? 'offline.remove' : 'offline.keep')}
            pressed={pinned}
            class={cx('is-large', pinned && 'has-text-link')}
            onClick={() => void setPinned(itemType, item.id, !pinned)}
        />
    );
}
