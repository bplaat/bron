/*
 * Copyright (c) 2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { Route, Switch } from 'wouter-preact';
import { Menubar } from './components/menubar.tsx';
import { EditorPage } from './pages/editor.tsx';
import { NotFoundPage } from './pages/notfound.tsx';
import { SettingsPage } from './pages/settings.tsx';
import { StagePage } from './pages/stage.tsx';

export function App() {
    return (
        <>
            <Menubar />

            <Switch>
                <Route path="/" component={StagePage} />
                <Route path="/editor" component={EditorPage} />
                <Route path="/settings" component={SettingsPage} />
                <Route component={NotFoundPage} />
            </Switch>
        </>
    );
}
