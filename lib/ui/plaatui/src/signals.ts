/*
 * Copyright (c) 2027 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { type Signal } from '@preact/signals';

// Binds a text field or select to a signal both ways: it shows the value and typing sets it
export function bindValue<T extends string>(signal: Signal<T>) {
    return {
        value: signal,
        onInput: (event: Event) => {
            signal.value = (event.currentTarget as HTMLInputElement).value as T;
        },
    };
}
