/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { $canGoBack, $canGoForward } from '../navigation.ts';
import { t } from '../services/i18n.service.ts';
import { cx } from '../utils.ts';
import { IconButton } from './buttons.tsx';
import { ChevronLeftIcon, ChevronRightIcon } from './icons.tsx';

// The desktop app has no buttons of a browser
export function HistoryButtons({ class: className }: { class?: string }) {
    return (
        <div class={cx('history-buttons', className)}>
            <IconButton
                icon={ChevronLeftIcon}
                label={t('app.back')}
                disabled={!$canGoBack.value}
                onClick={() => history.back()}
            />
            <IconButton
                icon={ChevronRightIcon}
                label={t('app.forward')}
                disabled={!$canGoForward.value}
                onClick={() => history.forward()}
            />
        </div>
    );
}
