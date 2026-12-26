/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { type ComponentChildren } from 'preact';
import { useEffect, useLayoutEffect, useRef, useState } from 'preact/hooks';
import { useLocation, useSearch } from 'wouter-preact';
import { isRestored, navigate } from '../navigation.ts';
import { t } from '../services/i18n.service.ts';
import { resetLikes } from '../services/library.service.ts';
import { handlePlayerKey, next, previous, resetPlayer, restorePlayer, togglePlay } from '../services/player.service.ts';
import { hasInsetTitleBar, isDesktop } from '../services/session.service.ts';
import { HistoryButtons } from './history-buttons.tsx';
import { MenuIcon } from './icons.tsx';
import { isMenuOpen, Menu } from './menu.tsx';
import { $playerOpen, FullPlayer, PlayerBar } from './player-bar.tsx';
import { Sidebar } from './sidebar.tsx';
import { TrackDialogs } from './track-menu.tsx';

const FOCUSABLE_FIELDS = 'input, select, textarea, [contenteditable]';

// Scroll places by url, for going back
const scrollPositions = new Map<string, number>();

export function AppLayout({ children }: { children: ComponentChildren }) {
    const [path] = useLocation();
    const search = useSearch();
    const url = `${path}?${search}`;
    const mainRef = useRef<HTMLElement>(null);
    const [sidebarOpen, setSidebarOpen] = useState(false);

    useLayoutEffect(() => {
        const main = mainRef.current!;
        main.scrollTop = (isRestored() && scrollPositions.get(url)) || 0;
        const save = () => scrollPositions.set(url, main.scrollTop);
        main.addEventListener('scroll', save, { passive: true });
        return () => main.removeEventListener('scroll', save);
    }, [url]);

    useEffect(() => setSidebarOpen(false), [path]);

    useEffect(() => {
        restorePlayer();
        return () => {
            resetPlayer();
            resetLikes();
        };
    }, []);

    useEffect(() => {
        if (!isDesktop()) return;
        window.addEventListener('keydown', handleHistoryKey);
        window.addEventListener('menuaction', handleMenuAction);
        return () => {
            window.removeEventListener('keydown', handleHistoryKey);
            window.removeEventListener('menuaction', handleMenuAction);
        };
    }, []);

    // Directly after rendering, so the first key is not missed
    useLayoutEffect(() => {
        function handleKeyDown(event: KeyboardEvent) {
            const target = event.target as Element;
            if (event.defaultPrevented || event.ctrlKey || event.metaKey || event.altKey) return;
            if (target.closest(FOCUSABLE_FIELDS) || isMenuOpen() || document.querySelector('dialog[open]')) return;
            if (event.key === 'Escape') setSidebarOpen(false);
            // A button that has the focus of the keyboard uses the space key itself
            if (event.key === ' ' && target.matches('button:focus-visible')) return;
            if (event.key === '/') {
                event.preventDefault();
                openSearch();
                return;
            }
            handlePlayerKey(event);
        }
        window.addEventListener('keydown', handleKeyDown);
        return () => window.removeEventListener('keydown', handleKeyDown);
    }, []);

    return (
        <>
            <div
                class="app"
                inert={$playerOpen.value ? true : undefined}
                onMouseDown={hasInsetTitleBar() ? moveWindow : undefined}
            >
                <a
                    class="skip-link button is-link"
                    href="#main"
                    onClick={(event) => {
                        event.preventDefault();
                        mainRef.current!.focus();
                    }}
                >
                    {t('nav.skip')}
                </a>
                <header class="topbar">
                    <button
                        class="button is-ghost"
                        type="button"
                        aria-label={t('nav.open')}
                        aria-expanded={sidebarOpen}
                        onClick={() => setSidebarOpen(true)}
                    >
                        <MenuIcon />
                    </button>
                    <a href="/">
                        <strong>BassieMusic</strong>
                    </a>
                    {isDesktop() && !hasInsetTitleBar() && <HistoryButtons />}
                </header>
                <Sidebar open={sidebarOpen} onClose={() => setSidebarOpen(false)} />
                <main ref={mainRef} class="main" id="main" tabIndex={-1}>
                    <div class="main-content">{children}</div>
                </main>
                <PlayerBar />
            </div>
            <TitleBar />
            <FullPlayer />
            <TrackDialogs />
            <Menu />
        </>
    );
}

declare global {
    interface Window {
        // Messages to the desktop app
        ipc?: { postMessage: (message: string) => void };
    }
}

// On macOS the desktop app has no title bar of its own, so the empty parts around the page move the window
function moveWindow(event: MouseEvent) {
    const target = event.target as HTMLElement;
    const isScrollbar = target.scrollHeight > target.clientHeight && event.offsetX >= target.clientWidth;
    if (event.button !== 0 || isScrollbar || target.closest('.main, .modal-card, a, button, input')) return;
    window.ipc?.postMessage(event.detail === 2 ? 'doubleClick' : 'drag');
}

// On macOS the back and forward buttons are next to the buttons of the window, elsewhere next to the app name
function TitleBar() {
    if (!hasInsetTitleBar()) return null;
    return (
        <div class="title-bar" onMouseDown={moveWindow}>
            {!$playerOpen.value && <HistoryButtons />}
        </div>
    );
}

function openSearch() {
    if (window.location.pathname === '/search') document.querySelector<HTMLElement>('#search')?.focus();
    else navigate('/search');
}

// The items of the menu bar of the desktop app
function handleMenuAction(event: Event) {
    const action = (event as CustomEvent<string>).detail;
    if (action === 'settings') navigate('/settings');
    else if (action === 'search') openSearch();
    else if (action === 'playPause') togglePlay();
    else if (action === 'next') next();
    else if (action === 'previous') previous();
}

// The keys of a browser to go back and forward
function handleHistoryKey(event: KeyboardEvent) {
    const isMac = /Mac/.test(navigator.platform);
    if (event.ctrlKey || event.shiftKey || event.metaKey !== isMac || event.altKey === isMac) return;
    const [back, forward] = isMac ? ['[', ']'] : ['ArrowLeft', 'ArrowRight'];
    if (event.key !== back && event.key !== forward) return;
    event.preventDefault();
    if (event.key === back) history.back();
    else history.forward();
}
