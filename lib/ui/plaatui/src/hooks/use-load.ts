/*
 * Copyright (c) 2027 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { type Signal, useSignal } from '@preact/signals';
import { useEffect } from 'preact/hooks';

// A signal with the result of a load when the component mounts, a load that ends after the component
// unmounted is dropped
export function useLoad<T>(load: () => Promise<T>, initial: T): Signal<T> {
    const value = useSignal(initial);
    useEffect(() => {
        let mounted = true;
        void load().then((data) => {
            if (mounted) value.value = data;
        });
        return () => {
            mounted = false;
        };
    }, []);
    return value;
}
