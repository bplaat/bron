/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { userInitials } from 'plaatui/utils';
import { type ComponentChildren } from 'preact';
import { useEffect, useState } from 'preact/hooks';
import { useLocation } from 'wouter-preact';
import { logout } from '../services/auth.service.ts';
import { t } from '../services/i18n.service.ts';
import { $playlists, loadPlaylists } from '../services/playlists.service.ts';
import { $authUser, hasInsetTitleBar, isDesktop } from '../services/session.service.ts';
import { cx } from '../utils.ts';
import { CoverCollage } from './cover.tsx';
import { HistoryButtons } from './history-buttons.tsx';
import {
    AccountMultipleIcon,
    AlbumIcon,
    type AlertIcon,
    ArtistIcon,
    CogIcon,
    DatabaseIcon,
    GenreIcon,
    HeartMultipleIcon,
    HistoryIcon,
    HomeIcon,
    LaptopIcon,
    MusicNoteIcon,
    PlaylistMusicIcon,
    PlaylistPlusIcon,
    SearchIcon,
} from './icons.tsx';
import { PlaylistDialog } from './playlist-dialog.tsx';

const MAX_PLAYLISTS = 10;

export function Sidebar({ open, onClose }: { open: boolean; onClose: () => void }) {
    const user = $authUser.value!;
    const [creating, setCreating] = useState(false);

    useEffect(() => void loadPlaylists(), []);

    return (
        <>
            {open && <div class="sidebar-backdrop" onClick={onClose} />}
            <nav class={cx('sidebar menu', open && 'is-open')} aria-label={t('nav.label')}>
                <div class="sidebar-title">
                    <a class="title is-4" href="/">
                        BassieMusic
                    </a>
                    {isDesktop() && !hasInsetTitleBar() && <HistoryButtons class="is-hidden-touch" />}
                    <button class="delete" type="button" aria-label={t('nav.close')} onClick={onClose} />
                </div>

                <div>
                    <SidebarSection label={t('nav.library')}>
                        <SidebarLink href="/" icon={HomeIcon} label={t('nav.home')} />
                        <SidebarLink href="/search" icon={SearchIcon} label={t('nav.search')} />
                        <SidebarLink href="/artists" icon={ArtistIcon} label={t('nav.artists')} />
                        <SidebarLink href="/genres" icon={GenreIcon} label={t('nav.genres')} />
                        <SidebarLink href="/albums" icon={AlbumIcon} label={t('nav.albums')} />
                        <SidebarLink href="/tracks" icon={MusicNoteIcon} label={t('nav.tracks')} />
                        <SidebarLink href="/playlists" icon={PlaylistMusicIcon} label={t('nav.playlists')} exact />
                        <SidebarLink href="/liked" icon={HeartMultipleIcon} label={t('nav.liked')} />
                        <SidebarLink href="/history" icon={HistoryIcon} label={t('nav.history')} />
                    </SidebarSection>

                    <SidebarSection label={t('nav.your_playlists')}>
                        <li>
                            <button type="button" onClick={() => setCreating(true)}>
                                <PlaylistPlusIcon />
                                <span>{t('playlist.create')}</span>
                            </button>
                        </li>
                        {$playlists.value.slice(0, MAX_PLAYLISTS).map((playlist) => (
                            <SidebarLink
                                key={playlist.id}
                                href={`/playlists/${playlist.id}`}
                                image={<CoverCollage coverIds={playlist.coverIds} />}
                                label={playlist.name}
                            />
                        ))}
                    </SidebarSection>

                    {user.role === 'admin' && !isDesktop() && (
                        <SidebarSection label={t('nav.admin')}>
                            <SidebarLink href="/admin/library" icon={DatabaseIcon} label={t('nav.library')} />
                            <SidebarLink href="/admin/users" icon={AccountMultipleIcon} label={t('nav.users')} />
                            <SidebarLink href="/admin/sessions" icon={LaptopIcon} label={t('nav.sessions')} />
                        </SidebarSection>
                    )}
                </div>

                {isDesktop() ? (
                    <ul class="menu-list sidebar-user">
                        <SidebarLink href="/settings" icon={CogIcon} label={t('nav.settings')} />
                    </ul>
                ) : (
                    <div class="sidebar-user">
                        <span class="avatar" aria-hidden="true">
                            {userInitials(user.firstName, user.lastName)}
                        </span>
                        <div>
                            <strong class="ellipsis">
                                {user.firstName} {user.lastName}
                            </strong>
                            <a href="/settings">{t('nav.settings')}</a>{' '}
                            <button class="link" type="button" onClick={() => void logout()}>
                                {t('nav.logout')}
                            </button>
                        </div>
                    </div>
                )}
            </nav>
            {creating && <PlaylistDialog onClose={() => setCreating(false)} />}
        </>
    );
}

function SidebarSection({ label, children }: { label: string; children: ComponentChildren }) {
    return (
        <>
            <p class="menu-label">{label}</p>
            <ul class="menu-list">{children}</ul>
        </>
    );
}

interface SidebarLinkProps {
    href: string;
    label: string;
    icon?: typeof AlertIcon;
    image?: ComponentChildren;
    exact?: boolean;
}

function SidebarLink({ href, label, icon: Icon, image, exact }: SidebarLinkProps) {
    const [path] = useLocation();
    const active = path === href || (!exact && href !== '/' && path.startsWith(`${href}/`));
    return (
        <li>
            <a href={href} class={cx(active && 'is-active')} aria-current={active ? 'page' : undefined}>
                {Icon ? <Icon /> : image}
                <span class="ellipsis">{label}</span>
            </a>
        </li>
    );
}
