/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { type ComponentChildren } from 'preact';
import { useId, useLayoutEffect, useRef, useState } from 'preact/hooks';
import { t } from '../services/i18n.service.ts';
import { cx } from '../utils.ts';

interface DialogProps {
    title: string;
    onClose: () => void;
    children: ComponentChildren;
    footer?: ComponentChildren;
    // Makes the dialog a form
    onSubmit?: () => void;
}

export function Dialog({ title, onClose, children, footer, onSubmit }: DialogProps) {
    const dialogRef = useRef<HTMLDialogElement>(null);
    const titleId = useId();
    const Card = onSubmit ? 'form' : 'div';

    useLayoutEffect(() => {
        const dialog = dialogRef.current!;
        const trigger = document.activeElement;
        dialog.showModal();
        // Start at the first field of the content instead of the close button
        dialog.querySelector<HTMLElement>('.modal-card-body :is(input, select):not(:disabled)')?.focus();
        return () => {
            dialog.close();
            if (trigger instanceof HTMLElement) trigger.focus();
        };
    }, []);

    return (
        <dialog
            ref={dialogRef}
            class="dialog"
            aria-labelledby={titleId}
            onCancel={(event) => {
                event.preventDefault();
                onClose();
            }}
            onPointerDown={(event) => event.target === dialogRef.current && onClose()}
        >
            <Card
                class="modal-card"
                onSubmit={(event: Event) => {
                    event.preventDefault();
                    onSubmit?.();
                }}
            >
                <header class="modal-card-head">
                    <h2 class="modal-card-title" id={titleId}>
                        {title}
                    </h2>
                    <button class="delete" type="button" aria-label={t('app.close')} onClick={onClose} />
                </header>
                <div class="modal-card-body">{children}</div>
                {footer && <footer class="modal-card-foot">{footer}</footer>}
            </Card>
        </dialog>
    );
}

interface ConfirmDialogProps {
    title: string;
    message: string;
    confirmLabel: string;
    danger?: boolean;
    onConfirm: () => Promise<unknown> | void;
    onClose: () => void;
}

export function ConfirmDialog({ title, message, confirmLabel, danger = true, onConfirm, onClose }: ConfirmDialogProps) {
    const [loading, setLoading] = useState(false);

    async function handleSubmit() {
        setLoading(true);
        await onConfirm();
        onClose();
    }

    return (
        <Dialog
            title={title}
            onClose={onClose}
            onSubmit={handleSubmit}
            footer={
                <>
                    <button class="button" type="button" onClick={onClose}>
                        {t('app.cancel')}
                    </button>
                    <button
                        class={cx('button', danger ? 'is-danger' : 'is-link', loading && 'is-loading')}
                        type="submit"
                        disabled={loading}
                    >
                        {confirmLabel}
                    </button>
                </>
            }
        >
            <p>{message}</p>
        </Dialog>
    );
}
