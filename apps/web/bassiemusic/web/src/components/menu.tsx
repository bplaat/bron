/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { signal } from '@preact/signals';
import { useEffect, useLayoutEffect, useRef, useState } from 'preact/hooks';
import { cx } from '../utils.ts';
import { type AlertIcon } from './icons.tsx';

interface MenuItem {
    label: string;
    icon?: typeof AlertIcon;
    href?: string;
    onClick?: () => void;
    // For a choice between items
    checked?: boolean;
}
export type MenuEntry = MenuItem | 'divider';

interface OpenMenu {
    label: string;
    entries: MenuEntry[];
    x: number;
    y: number;
    // Align the right side of the menu with x
    alignRight: boolean;
    trigger: HTMLElement;
}

const $menu = signal<OpenMenu | null>(null);
export const isMenuOpen = () => $menu.value !== null;

// Opens a menu below a button, or at the pointer for the contextmenu event
export function openMenu(event: MouseEvent, label: string, entries: MenuEntry[]) {
    event.preventDefault();
    event.stopPropagation();
    const target = event.currentTarget as HTMLElement;
    if (event.type === 'contextmenu') {
        const trigger = target.querySelector<HTMLElement>('[aria-haspopup]') ?? target;
        $menu.value = { label, entries, x: event.clientX, y: event.clientY, alignRight: false, trigger };
        return;
    }
    const rect = target.getBoundingClientRect();
    const alignRight = rect.left > window.innerWidth / 2;
    const x = alignRight ? rect.right : rect.left;
    $menu.value = { label, entries, x, y: rect.bottom + 4, alignRight, trigger: target };
}

function closeMenu(restoreFocus = false) {
    const menu = $menu.value;
    $menu.value = null;
    if (restoreFocus) menu?.trigger.focus();
}

// Shows the open menu, must be rendered once
export function Menu() {
    const menu = $menu.value;
    return menu && <MenuContent key={`${menu.x},${menu.y},${menu.label}`} menu={menu} />;
}

function MenuContent({ menu }: { menu: OpenMenu }) {
    const ref = useRef<HTMLDivElement>(null);
    const [position, setPosition] = useState({ left: menu.x, top: menu.y });

    useLayoutEffect(() => {
        const { offsetWidth, offsetHeight } = ref.current!;
        const left = menu.alignRight ? menu.x - offsetWidth : menu.x;
        setPosition({
            left: Math.max(8, Math.min(left, window.innerWidth - offsetWidth - 8)),
            top: Math.max(8, Math.min(menu.y, window.innerHeight - offsetHeight - 8)),
        });
        ref.current!.querySelector<HTMLElement>('.dropdown-item')?.focus({ preventScroll: true });
    }, [menu]);

    useEffect(() => {
        const close = () => closeMenu();
        window.addEventListener('resize', close);
        window.addEventListener('popstate', close);
        return () => {
            window.removeEventListener('resize', close);
            window.removeEventListener('popstate', close);
        };
    }, []);

    function handleKeyDown(event: KeyboardEvent) {
        const items = [...ref.current!.querySelectorAll<HTMLElement>('.dropdown-item')];
        const index = items.indexOf(document.activeElement as HTMLElement);
        const focus = {
            ArrowDown: (index + 1) % items.length,
            ArrowUp: (index - 1 + items.length) % items.length,
            Home: 0,
            End: items.length - 1,
        }[event.key];
        event.stopPropagation();
        if (focus !== undefined) {
            event.preventDefault();
            items[focus].focus();
        } else if (event.key === 'Escape' || event.key === 'Tab') {
            event.preventDefault();
            closeMenu(true);
        }
    }

    return (
        <>
            <div
                class="menu-backdrop"
                onPointerDown={() => closeMenu()}
                onWheel={() => closeMenu()}
                onContextMenu={(event) => {
                    event.preventDefault();
                    closeMenu();
                }}
            />
            <div
                ref={ref}
                class="context-menu dropdown-content"
                role="menu"
                aria-label={menu.label}
                style={{ left: `${position.left}px`, top: `${position.top}px` }}
                onKeyDown={handleKeyDown}
            >
                <p class="context-menu-title">{menu.label}</p>
                {menu.entries.map((entry, index) =>
                    entry === 'divider' ? (
                        <hr key={index} class="dropdown-divider" />
                    ) : (
                        <MenuEntryItem key={index} item={entry} />
                    ),
                )}
            </div>
        </>
    );
}

function MenuEntryItem({ item: { label, icon: Icon, href, checked, onClick } }: { item: MenuItem }) {
    const props = {
        class: cx('dropdown-item', checked && 'is-active'),
        role: checked === undefined ? ('menuitem' as const) : ('menuitemradio' as const),
        'aria-checked': checked,
        tabIndex: -1,
        onClick: () => {
            // Links and dialogs move the focus themselves
            closeMenu(!href);
            onClick?.();
        },
    };
    const content = (
        <>
            {Icon && <Icon class="is-small" />}
            <span>{label}</span>
        </>
    );
    return href ? (
        <a {...props} href={href}>
            {content}
        </a>
    ) : (
        <button {...props} type="button">
            {content}
        </button>
    );
}
