/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { useEffect } from 'preact/hooks';
import { Redirect, Route, Switch, useLocation } from 'wouter-preact';
import { AppLayout } from './components/app-layout.tsx';
import { Loading, LoadError } from './components/states.tsx';
import { clearFetchCache } from './hooks/use-fetch.ts';
import { clearListCache } from './hooks/use-infinite-list.ts';
import { clearPageCache } from './hooks/use-pages.ts';
import { useTheme } from './hooks/use-theme.ts';
import { navigate } from './navigation.ts';
import { AdminLibraryPage } from './pages/admin/library.tsx';
import { AdminSessionsPage } from './pages/admin/sessions.tsx';
import { AdminUsersPage } from './pages/admin/users.tsx';
import { AlbumPage } from './pages/album.tsx';
import { ArtistPage } from './pages/artist.tsx';
import { CallbackPage } from './pages/auth/callback.tsx';
import { ForgotPasswordPage } from './pages/auth/forgot-password.tsx';
import { LoginPage } from './pages/auth/login.tsx';
import { ResetPasswordPage } from './pages/auth/reset-password.tsx';
import { GenrePage } from './pages/genre.tsx';
import { HistoryPage } from './pages/history.tsx';
import { HomePage } from './pages/home.tsx';
import { AlbumsPage, ArtistsPage, GenresPage, PlaylistsPage, TracksPage } from './pages/library.tsx';
import { LikedPage } from './pages/liked.tsx';
import { NotFoundPage } from './pages/not-found.tsx';
import { PlaylistPage } from './pages/playlist.tsx';
import { QueuePage } from './pages/queue.tsx';
import { SearchPage } from './pages/search.tsx';
import { SettingsAccountPage } from './pages/settings/account.tsx';
import { SettingsDesktopPage } from './pages/settings/desktop.tsx';
import { SettingsSessionsPage } from './pages/settings/sessions.tsx';
import { $unreachable, initAuth } from './services/auth.service.ts';
import { loadDesktop } from './services/desktop.service.ts';
import { setLanguage } from './services/i18n.service.ts';
import { $authUser, hasInsetTitleBar, isDesktop } from './services/session.service.ts';

// Opens links to other pages of the app without loading everything again
function handleLinkClick(event: MouseEvent) {
    const link = (event.target as Element).closest('a');
    if (event.defaultPrevented || event.button !== 0 || !link || link.target || link.download) return;
    if (event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
    if (link.origin !== window.location.origin || link.protocol === 'blob:') return;
    event.preventDefault();
    if (link.href !== window.location.href) navigate(link.pathname + link.search);
}

export function App() {
    const user = $authUser.value;
    const [location] = useLocation();

    useEffect(() => {
        void initAuth();
        document.addEventListener('click', handleLinkClick);
        return () => document.removeEventListener('click', handleLinkClick);
    }, []);

    useEffect(() => setLanguage(user?.language ?? 'system'), [user?.language]);
    useTheme(user?.theme);

    useEffect(() => {
        if (!user) return;
        document.documentElement.classList.toggle('has-title-bar', hasInsetTitleBar());
        document.documentElement.classList.toggle('has-window-buttons', hasInsetTitleBar());
        if (isDesktop()) void loadDesktop();
        return () => {
            clearFetchCache();
            clearListCache();
            clearPageCache();
        };
    }, [user?.id]);

    if ($unreachable.value) return <LoadError error={503} onRetry={() => void initAuth()} />;
    if (user === undefined) return <Loading />;

    // Pages that work with and without a session
    if (location === '/auth/forgot-password') return <ForgotPasswordPage />;
    if (location === '/auth/reset-password') return <ResetPasswordPage />;
    // The callback also works with a session: a login of an app can come from a browser that is logged in
    if (location === '/auth/callback') return <CallbackPage />;

    if (user === null) return <LoginPage />;

    return (
        <AppLayout key={user.id}>
            <Switch>
                <Route path="/" component={HomePage} />
                <Route path="/search" component={SearchPage} />
                <Route path="/artists" component={ArtistsPage} />
                <Route path="/artists/:id" component={ArtistPage} />
                <Route path="/albums" component={AlbumsPage} />
                <Route path="/albums/:id" component={AlbumPage} />
                <Route path="/genres" component={GenresPage} />
                <Route path="/genres/:id/:tab?" component={GenrePage} />
                <Route path="/tracks" component={TracksPage} />
                <Route path="/playlists" component={PlaylistsPage} />
                <Route path="/playlists/:id" component={PlaylistPage} />
                <Route path="/liked/:tab?" component={LikedPage} />
                <Route path="/history" component={HistoryPage} />
                <Route path="/queue" component={QueuePage} />
                {isDesktop() ? (
                    <Route path="/settings" component={SettingsDesktopPage} />
                ) : (
                    <Route path="/settings" component={SettingsAccountPage} />
                )}
                {!isDesktop() && <Route path="/settings/sessions" component={SettingsSessionsPage} />}
                {!isDesktop() && user.role === 'admin' && (
                    <Route path="/admin/:page">
                        {({ page }) =>
                            page === 'library' ? (
                                <AdminLibraryPage />
                            ) : page === 'users' ? (
                                <AdminUsersPage />
                            ) : page === 'sessions' ? (
                                <AdminSessionsPage />
                            ) : (
                                <NotFoundPage />
                            )
                        }
                    </Route>
                )}
                <Route path="/auth/*?">
                    <Redirect to="/" replace />
                </Route>
                <Route component={NotFoundPage} />
            </Switch>
        </AppLayout>
    );
}
