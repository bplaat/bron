/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 * SPDX-License-Identifier: MIT
 */

const RIGHT_CLICK_INTERVAL = 400;
const RIGHT_CLICK_RADIUS = 24;
const STATS_PREFERENCE = 'winxp-show-stats';

interface VmActions {
    reset: (disk: boolean) => void;
    download: () => void;
    load: () => void;
}

export function setupVmMenu(actions: VmActions, updateStats: (visible: boolean) => void) {
    const menu = document.querySelector<HTMLElement>('#vm-menu')!;
    const screen = document.querySelector<HTMLElement>('#screen')!;
    const stats = document.querySelector<HTMLElement>('#vm-stats')!;
    const toggle = menu.querySelector<HTMLButtonElement>('#vm-menu-stats')!;
    const items = [...menu.querySelectorAll('button')];
    const isOpen = () => menu.matches(':popover-open');

    function setStats(visible: boolean) {
        stats.hidden = !visible;
        toggle.textContent = visible ? 'Hide stats for nerds' : 'Show stats for nerds';
        toggle.setAttribute('aria-checked', String(visible));
        updateStats(visible);
    }

    function saveStats(visible: boolean) {
        setStats(visible);
        try {
            localStorage.setItem(STATS_PREFERENCE, String(visible));
        } catch {
            // Keep the in-page setting when storage is unavailable.
        }
    }

    try {
        setStats(localStorage.getItem(STATS_PREFERENCE) === 'true');
    } catch {
        setStats(false);
    }

    function close() {
        menu.hidePopover();
        screen.focus({ preventScroll: true });
    }

    toggle.addEventListener('click', () => {
        close();
        saveStats(stats.hidden === true);
    });
    const hideStats = document.getElementById('vm-stats-close')!;
    hideStats.addEventListener('click', () => {
        saveStats(false);
        screen.focus({ preventScroll: true });
    });
    hideStats.addEventListener('keydown', (event) => event.stopPropagation());
    const commands = {
        'vm-menu-download': actions.download,
        'vm-menu-load': actions.load,
        'vm-menu-reset': () => actions.reset(false),
        'vm-menu-disk': () => actions.reset(true),
    };
    for (const [id, action] of Object.entries(commands)) {
        document.getElementById(id)!.addEventListener('click', () => {
            close();
            action();
        });
    }

    function open(x: number, y: number) {
        if (!isOpen()) menu.showPopover();
        const { offsetWidth, offsetHeight } = menu;
        const edge = 8;
        menu.style.left = `${Math.max(edge, Math.min(x, innerWidth - offsetWidth - edge))}px`;
        menu.style.top = `${Math.max(edge, Math.min(y, innerHeight - offsetHeight - edge))}px`;
        toggle.focus({ preventScroll: true });
    }

    // The first click belongs to Windows. Catch the second press and release before v86's window listeners.
    let firstClick: MouseEvent | null = null;
    let menuPoint: [number, number] | null = null;
    window.addEventListener(
        'mousedown',
        (event) => {
            const previous = firstClick;
            firstClick = null;
            if (event.button !== 2 || isOpen() || stats.contains(event.target as Node)) return;
            if (
                previous &&
                event.timeStamp - previous.timeStamp <= RIGHT_CLICK_INTERVAL &&
                Math.hypot(event.clientX - previous.clientX, event.clientY - previous.clientY) <= RIGHT_CLICK_RADIUS
            ) {
                event.preventDefault();
                event.stopImmediatePropagation();
                // Like Windows, the pointer sits just inside the menu's corner
                menuPoint = [event.clientX - 1, event.clientY - 1];
            } else {
                firstClick = event;
            }
        },
        true,
    );
    window.addEventListener(
        'mouseup',
        (event) => {
            if (event.button !== 2 || !menuPoint) return;
            event.preventDefault();
            event.stopImmediatePropagation();
            // Open after pointerup so the browser cannot light-dismiss the popover on the same click.
            open(...menuPoint);
            menuPoint = null;
        },
        true,
    );
    window.addEventListener('blur', () => {
        firstClick = null;
        menuPoint = null;
    });
    window.addEventListener('contextmenu', (event) => event.preventDefault());

    window.addEventListener(
        'keydown',
        (event) => {
            if (event.key !== 'ContextMenu' && !(event.shiftKey && event.key === 'F10')) return;
            event.preventDefault();
            event.stopImmediatePropagation();
            if (!event.repeat) open(12, 12);
        },
        true,
    );
    menu.addEventListener('keydown', (event) => {
        event.stopPropagation();
        const index = items.indexOf(document.activeElement as HTMLButtonElement);
        switch (event.key) {
            case 'Escape':
                close();
                break;
            case 'Tab':
                close();
                return;
            case 'ArrowDown':
                items[(index + 1) % items.length].focus();
                break;
            case 'ArrowUp':
                items[(index - 1 + items.length) % items.length].focus();
                break;
            case 'Home':
                items[0].focus();
                break;
            case 'End':
                items.at(-1)!.focus();
                break;
            default:
                return;
        }
        event.preventDefault();
    });
    window.addEventListener('resize', () => {
        if (isOpen()) close();
    });
}
