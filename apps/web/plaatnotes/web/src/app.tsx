/*
 * Copyright (c) 2025-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { LoadingText, useTheme } from 'plaatui';
import { useEffect } from 'preact/hooks';
import { Redirect, Route, Switch, useLocation } from 'wouter-preact';
import { AdminUsers } from './pages/admin/users.tsx';
import { ArchivePage } from './pages/archive.tsx';
import { AuthCallback } from './pages/auth/callback.tsx';
import { AuthForgotPassword } from './pages/auth/forgot-password.tsx';
import { AuthLogin } from './pages/auth/login.tsx';
import { AuthResetPassword } from './pages/auth/reset-password.tsx';
import { DropsPage } from './pages/drops.tsx';
import { Home } from './pages/home.tsx';
import { NotesShow } from './pages/notes/show.tsx';
import { NotFound } from './pages/notfound.tsx';
import { SettingsAccount } from './pages/settings/account.tsx';
import { SettingsImports } from './pages/settings/imports.tsx';
import { SettingsSessions } from './pages/settings/sessions.tsx';
import { TrashPage } from './pages/trash.tsx';
import { $authUser, initAuth } from './services/auth.service.ts';
import { setLanguage, t } from './services/i18n.service.ts';

export function App() {
    useEffect(() => {
        void initAuth();
    }, []);

    const authUser = $authUser.value;
    const [location] = useLocation();

    useEffect(() => {
        setLanguage(authUser?.language ?? 'system');
    }, [authUser]);

    useTheme(authUser?.theme ?? 'system');

    // Show loading screen while auth resolves
    if (authUser === undefined) {
        return (
            <div class="centered-screen">
                <LoadingText>{t('app.loading')}</LoadingText>
            </div>
        );
    }

    // Pages that work with and without a session
    if (location === '/auth/forgot-password') return <AuthForgotPassword />;
    if (location === '/auth/reset-password') return <AuthResetPassword />;
    // The callback also works with a session: a login of an app can come from a browser that is logged in
    if (location === '/auth/callback') return <AuthCallback />;

    // Render login directly when unauthenticated so no authenticated page ever
    // renders with a null user (e.g. after logout while on a protected page)
    if (authUser === null) {
        return <AuthLogin />;
    }

    return (
        <Switch>
            <Route path="/" component={Home} />
            <Route path="/archive" component={ArchivePage} />
            <Route path="/trash" component={TrashPage} />
            <Route path="/drops" component={DropsPage} />
            <Route path="/notes/create" component={NotesShow} />
            <Route path="/notes/:note_id" component={NotesShow} />
            <Route path="/settings" component={SettingsAccount} />
            <Route path="/settings/sessions" component={SettingsSessions} />
            <Route path="/settings/imports" component={SettingsImports} />
            <Route path="/admin/users" component={AdminUsers} />
            <Route path="/auth/login">
                <Redirect to="/" replace />
            </Route>
            <Route component={NotFound} />
        </Switch>
    );
}
