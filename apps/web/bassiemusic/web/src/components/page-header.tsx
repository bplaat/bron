/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { type ComponentChildren } from 'preact';
import { useSearch } from 'wouter-preact';
import { goBack, navigate } from '../navigation.ts';
import { t } from '../services/i18n.service.ts';
import { cx } from '../utils.ts';
import { IconButton } from './buttons.tsx';
import { ArrowLeftIcon, SortIcon } from './icons.tsx';
import { openMenu } from './menu.tsx';

export function PageHeader({ title, count, children }: PageHeaderProps) {
    return (
        <header class="page-header">
            <h1 class="title">{title}</h1>
            {count && <span class="page-count">{count}</span>}
            {children && <div class="buttons">{children}</div>}
        </header>
    );
}

interface PageHeaderProps {
    title: string;
    count?: string;
    children?: ComponentChildren;
}

interface DetailHeaderProps {
    // Page to go to when there is no page to go back to
    back: string;
    image?: ComponentChildren;
    title: string;
    children: ComponentChildren;
    buttons: ComponentChildren;
}

// The top of the page of an album, artist, genre or playlist
export function DetailHeader({ back, image, title, children, buttons }: DetailHeaderProps) {
    return (
        <>
            <IconButton icon={ArrowLeftIcon} label={t('app.back')} class="back-button" onClick={() => goBack(back)} />
            <header class={cx('detail-header', !image && 'has-no-image')}>
                {image && <div class="detail-image">{image}</div>}
                <div class="detail-info">
                    <h1 class="title">{title}</h1>
                    {children}
                    <div class="buttons">{buttons}</div>
                </div>
            </header>
        </>
    );
}

// The sort of a list is in the url, the first option is the default
export function useSort<T extends string>(options: Record<T, string>): [T, (sort: T) => void] {
    const params = new URLSearchParams(useSearch());
    const keys = Object.keys(options) as T[];
    const sort = keys.find((key) => key === params.get('sort')) ?? keys[0];
    return [
        sort,
        (sort) => {
            params.set('sort', sort);
            navigate(`${window.location.pathname}?${params}`, { replace: true });
        },
    ];
}

interface SortButtonProps<T extends string> {
    options: Record<T, string>;
    sort: T;
    onSort: (sort: T) => void;
}

export function SortButton<T extends string>({ options, sort, onSort }: SortButtonProps<T>) {
    return (
        <button
            class="button"
            type="button"
            aria-haspopup="menu"
            onClick={(event) =>
                openMenu(
                    event,
                    t('sort.label'),
                    (Object.keys(options) as T[]).map((key) => ({
                        label: options[key],
                        checked: key === sort,
                        onClick: () => onSort(key),
                    })),
                )
            }
        >
            <SortIcon />
            <span>{options[sort]}</span>
        </button>
    );
}
