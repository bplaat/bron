/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { type ComponentChildren } from 'preact';
import { usePageTitle } from '../navigation.ts';

interface AuthLayoutProps {
    title: string;
    text?: string;
    // An error or success message above the content
    message?: { text: string; error: boolean } | null;
    children?: ComponentChildren;
}

export function AuthLayout({ title, text, message, children }: AuthLayoutProps) {
    usePageTitle(title);
    return (
        <main class="auth">
            <div class="box">
                <img src="/assets/icon.svg" alt="" width={64} height={64} />
                <h1 class="title is-4">{title}</h1>
                {text && <p class="block">{text}</p>}
                {message && (
                    <div
                        class={message.error ? 'notification is-danger' : 'notification'}
                        role={message.error ? 'alert' : 'status'}
                    >
                        {message.text}
                    </div>
                )}
                {children}
            </div>
        </main>
    );
}
