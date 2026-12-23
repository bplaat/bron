/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { type ComponentChildren } from 'preact';
import './login.css';

export interface LoginLayoutProps {
    children: ComponentChildren;
    image: string;
    name: string;
    tagline: string;
    footer?: ComponentChildren;
}

export function LoginLayout({ children, image, name, tagline, footer }: LoginLayoutProps) {
    return (
        <div class="login">
            <div class="login-header">
                <img src={image} alt="" />
                <h1 class="login-title">{name}</h1>
                <p class="login-tagline">{tagline}</p>
            </div>
            <div class="login-card">{children}</div>
            {footer && <p class="login-footer">{footer}</p>}
        </div>
    );
}
