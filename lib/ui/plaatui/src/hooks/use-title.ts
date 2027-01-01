/*
 * Copyright (c) 2027 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { useEffect } from 'preact/hooks';

// The name of the app, from the title of its index.html
const APP_NAME = document.title;

// Sets the title of the window to the name of the page and the app
export function useTitle(page?: string) {
    useEffect(() => {
        document.title = page ? `${APP_NAME} - ${page}` : APP_NAME;
    }, [page]);
}
