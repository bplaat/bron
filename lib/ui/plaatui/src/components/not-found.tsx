/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { Button } from './button.tsx';
import { ArrowLeftIcon, TextBoxIcon } from './icons.tsx';
import { IconText } from './layout.tsx';
import './not-found.css';

export interface NotFoundPageProps {
    message: string;
    homeLabel: string;
    onHome: () => void;
}

export function NotFoundPage({ message, homeLabel, onHome }: NotFoundPageProps) {
    return (
        <div class="notfound">
            <TextBoxIcon class="is-huge" />
            <h1 class="notfound-code">404</h1>
            <p>{message}</p>
            <Button onClick={onHome}>
                <IconText>
                    <ArrowLeftIcon class="is-sm" />
                    {homeLabel}
                </IconText>
            </Button>
        </div>
    );
}
