/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { LoadingText } from 'plaatui';
import { useEffect } from 'preact/hooks';
import { Redirect, Route, Switch, useLocation } from 'wouter-preact';
import { AdminApps } from './pages/admin/apps.tsx';
import { AdminEvents } from './pages/admin/events.tsx';
import { AdminGroups } from './pages/admin/groups.tsx';
import { AdminUsers } from './pages/admin/users.tsx';
import { AuthDenied } from './pages/auth/denied.tsx';
import { AuthLogin } from './pages/auth/login.tsx';
import { AuthLogout } from './pages/auth/logout.tsx';
import { AuthVerifyEmail } from './pages/auth/verify-email.tsx';
import { ConnectedApps } from './pages/connected-apps.tsx';
import { Home } from './pages/home.tsx';
import { NotFound } from './pages/notfound.tsx';
import { SettingsAccount } from './pages/settings/account.tsx';
import { SettingsSecurity } from './pages/settings/security.tsx';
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
        const theme = authUser?.theme ?? 'system';
        const mq = window.matchMedia('(prefers-color-scheme: dark)');
        function applyTheme() {
            document.documentElement.classList.toggle('dark', theme === 'dark' || (theme === 'system' && mq.matches));
        }
        applyTheme();
        if (theme !== 'system') return;
        mq.addEventListener('change', applyTheme);
        return () => mq.removeEventListener('change', applyTheme);
    }, [authUser]);

    if (authUser === undefined) {
        return (
            <div class="centered-screen">
                <LoadingText>{t('app.loading')}</LoadingText>
            </div>
        );
    }

    // Pages that work with and without a session
    if (location === '/logout') return <AuthLogout />;
    if (location === '/denied') return <AuthDenied />;
    if (location === '/verify-email') return <AuthVerifyEmail />;

    // Render login directly when unauthenticated, so no page ever renders without a user
    if (authUser === null || location === '/login') return <AuthLogin />;

    const isAdmin = authUser.role === 'admin';
    return (
        <Switch>
            <Route path="/" component={Home} />
            <Route path="/connected-apps" component={ConnectedApps} />
            <Route path="/settings" component={SettingsAccount} />
            <Route path="/settings/security" component={SettingsSecurity} />
            <Route path="/settings/sessions" component={SettingsSessions} />
            {isAdmin && <Route path="/admin/users" component={AdminUsers} />}
            {isAdmin && <Route path="/admin/groups" component={AdminGroups} />}
            {isAdmin && <Route path="/admin/apps" component={AdminApps} />}
            {isAdmin && <Route path="/admin/events" component={AdminEvents} />}
            <Route path="/admin/:rest*">
                <Redirect to="/" replace />
            </Route>
            <Route component={NotFound} />
        </Switch>
    );
}
