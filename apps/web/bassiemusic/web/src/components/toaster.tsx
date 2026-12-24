/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { useLayoutEffect, useRef } from 'preact/hooks';
import { t } from '../services/i18n.service.ts';
import { $toasts, dismissToast } from '../services/toast.service.ts';
import { cx } from '../utils.ts';

export function Toaster() {
    const ref = useRef<HTMLDivElement>(null);

    // Open it again for each toast, so it is also above the dialog that is open
    useLayoutEffect(() => {
        ref.current!.hidePopover();
        if ($toasts.value.length > 0) ref.current!.showPopover();
    }, [$toasts.value]);

    return (
        <div ref={ref} class="toaster" popover="manual" role="status" aria-live="polite">
            {$toasts.value.map(({ id, message, error }) => (
                <div key={id} class={cx('toast', error && 'is-danger')}>
                    <span>{message}</span>
                    <button
                        class="delete is-small"
                        type="button"
                        aria-label={t('app.close')}
                        onClick={() => dismissToast(id)}
                    />
                </div>
            ))}
        </div>
    );
}
