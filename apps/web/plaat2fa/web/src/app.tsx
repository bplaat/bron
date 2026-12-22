/*
 * Copyright (c) 2025-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { LoadingText } from 'plaatui';
import { useEffect } from 'preact/hooks';
import { Redirect, Route, Switch, useLocation } from 'wouter-preact';
import { AccountsShow } from './pages/accounts/show.tsx';
import { AdminUsers } from './pages/admin/users.tsx';
import { AuthCallback } from './pages/auth/callback.tsx';
import { AuthLogin } from './pages/auth/login.tsx';
import { GroupsPage } from './pages/groups.tsx';
import { Home } from './pages/home.tsx';
import { NotFound } from './pages/notfound.tsx';
import { SettingsAccount } from './pages/settings/account.tsx';
import { SettingsExports } from './pages/settings/exports.tsx';
import { SettingsImports } from './pages/settings/imports.tsx';
import { SettingsSessions } from './pages/settings/sessions.tsx';
import { $authUser, initAuth } from './services/auth.service.ts';
import { setLanguage, t } from './services/i18n.service.ts';

export function App() {
    useEffect(() => {
        void initAuth();
    }, []);

    const authUser = $authUser.value;
    const [location] = useLocation();

    useEffect(() => {
        if (authUser) setLanguage(authUser.language);
    }, [authUser]);

    useEffect(() => {
        function applyTheme() {
            const theme = authUser?.theme ?? 'system';
            const isDark =
                theme === 'dark' || (theme === 'system' && window.matchMedia('(prefers-color-scheme: dark)').matches);
            document.documentElement.classList.toggle('dark', isDark);
        }
        applyTheme();
        const theme = authUser?.theme ?? 'system';
        if (theme === 'system') {
            const mq = window.matchMedia('(prefers-color-scheme: dark)');
            mq.addEventListener('change', applyTheme);
            return () => mq.removeEventListener('change', applyTheme);
        }
    }, [authUser]);

    // Show loading screen while auth resolves
    if (authUser === undefined) {
        return (
            <div class="centered-screen">
                <LoadingText>{t('app.loading')}</LoadingText>
            </div>
        );
    }

    // Render login directly when unauthenticated so no authenticated page ever
    // renders with a null user (e.g. after logout while on a protected page)
    if (authUser === null) {
        return location === '/auth/callback' ? <AuthCallback /> : <AuthLogin />;
    }

    return (
        <Switch>
            <Route path="/" component={Home} />
            <Route path="/accounts/create" component={AccountsShow} />
            <Route path="/accounts/:account_id" component={AccountsShow} />
            <Route path="/groups" component={GroupsPage} />
            <Route path="/settings" component={SettingsAccount} />
            <Route path="/settings/sessions" component={SettingsSessions} />
            <Route path="/settings/imports" component={SettingsImports} />
            <Route path="/settings/exports" component={SettingsExports} />
            <Route path="/admin/users" component={AdminUsers} />
            <Route path="/auth/callback">
                <Redirect to="/" replace />
            </Route>
            <Route component={NotFound} />
        </Switch>
    );
}
