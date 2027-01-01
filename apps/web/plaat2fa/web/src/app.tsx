/*
 * Copyright (c) 2025-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { LoadingText, useTheme } from 'plaatui';
import {
    $authUser,
    AccountPage,
    ForgotPasswordPage,
    initAuth,
    LoginPage,
    OidcCallbackPage,
    ResetPasswordPage,
    SessionsPage,
    UsersPage,
} from 'plaatui-account';
import { useEffect } from 'preact/hooks';
import { Redirect, Route, Switch, useLocation } from 'wouter-preact';
import { AdminLayout } from './components/admin-layout.tsx';
import { SettingsLayout } from './components/settings-layout.tsx';
import { AccountsShow } from './pages/accounts/show.tsx';
import { GroupsPage } from './pages/groups.tsx';
import { Home } from './pages/home.tsx';
import { NotFound } from './pages/notfound.tsx';
import { SettingsExports } from './pages/settings/exports.tsx';
import { SettingsImports } from './pages/settings/imports.tsx';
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
    if (location === '/auth/forgot-password') return <ForgotPasswordPage />;
    if (location === '/auth/reset-password') return <ResetPasswordPage />;
    // The callback also works with a session: a login of an app can come from a browser that is logged in
    if (location === '/auth/callback') return <OidcCallbackPage />;

    // Render login directly when unauthenticated so no authenticated page ever
    // renders with a null user (e.g. after logout while on a protected page)
    if (authUser === null) {
        return <LoginPage />;
    }

    return (
        <Switch>
            <Route path="/" component={Home} />
            <Route path="/accounts/create" component={AccountsShow} />
            <Route path="/accounts/:account_id" component={AccountsShow} />
            <Route path="/groups" component={GroupsPage} />
            <Route path="/settings">
                <SettingsLayout>
                    <AccountPage />
                </SettingsLayout>
            </Route>
            <Route path="/settings/sessions">
                <SettingsLayout>
                    <SessionsPage />
                </SettingsLayout>
            </Route>
            <Route path="/settings/imports" component={SettingsImports} />
            <Route path="/settings/exports" component={SettingsExports} />
            <Route path="/admin/users">
                <AdminLayout>
                    <UsersPage />
                </AdminLayout>
            </Route>
            <Route path="/auth/login">
                <Redirect to="/" replace />
            </Route>
            <Route component={NotFound} />
        </Switch>
    );
}
