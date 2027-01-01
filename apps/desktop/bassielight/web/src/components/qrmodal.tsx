/*
 * Copyright (c) 2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { useLayoutEffect, useRef } from 'preact/hooks';
import encodeQR from 'qr';
import { CloseIcon } from './icons.tsx';
import './qrmodal.css';

export function QrModal({ contents, onClose }: { contents: string; onClose: () => void }) {
    const dialogRef = useRef<HTMLDialogElement>(null);

    useLayoutEffect(() => {
        dialogRef.current?.showModal();
    }, []);

    return (
        // The cancel event of a dialog is its Escape key, and a click on it is one on its backdrop
        // oxlint-disable-next-line jsx-a11y/no-noninteractive-element-interactions, jsx-a11y/click-events-have-key-events
        <dialog
            ref={dialogRef}
            class="modal"
            aria-label="QR-code"
            onCancel={(event) => {
                event.preventDefault();
                onClose();
            }}
            onClick={(event) => {
                if (event.target === event.currentTarget) onClose();
            }}
        >
            <button class="button modal-close" aria-label="Close" onClick={onClose}>
                <CloseIcon />
            </button>

            <div class="qr-code" dangerouslySetInnerHTML={{ __html: encodeQR(contents, 'svg') }} />
            <p class="block">
                <a href={contents} target="_blank" rel="noopener noreferrer">
                    {contents}
                </a>
            </p>
        </dialog>
    );
}
