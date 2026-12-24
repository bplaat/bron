/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { render } from 'preact';
import './app.css';
import { App } from './app.tsx';
import { Toaster } from './components/toaster.tsx';
import './services/cover-color.service.ts';

render(
    <>
        <App />
        <Toaster />
    </>,
    document.getElementById('app')!,
);
