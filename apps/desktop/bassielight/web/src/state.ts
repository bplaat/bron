/*
 * Copyright (c) 2025-2027 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { batch, signal, type Signal } from '@preact/signals';
import { ipc } from './ipc.ts';
import { capitalize } from './utils.ts';

export type UsbStatus =
    | { state: 'connected' }
    | { state: 'disconnected' }
    | {
          state: 'error';
          category: 'access' | 'busy' | 'noDevice' | 'timeout' | 'pipe' | 'unsupported' | 'other';
      };

// Whether the DMX output runs, the stage page starts it
export const $dmxLive = signal(false);
export const $usbStatus = signal<UsbStatus>({ state: 'disconnected' });

ipc.on('start', () => ($dmxLive.value = true));
ipc.on('stop', () => ($dmxLive.value = false));
ipc.on('usbStatusChanged', (data) => ($usbStatus.value = (data as { status: UsbStatus }).status));
void ipc.request('getUsbStatus').then((data) => ($usbStatus.value = (data as { status: UsbStatus }).status));

export interface StageState {
    color: number;
    toggleColor: number;
    intensity: number;
    toggleTween: string;
    toggleSpeed: number | null;
    strobeSpeed: number | null;
    mode: string;
    switchesToggle: boolean[];
    switchesPress: boolean[];
}

const STAGE_KEYS = [
    'color',
    'toggleColor',
    'intensity',
    'toggleTween',
    'toggleSpeed',
    'strobeSpeed',
    'mode',
    'switchesToggle',
    'switchesPress',
] as const satisfies readonly (keyof StageState)[];

// The settings of the stage, undefined until they are loaded. The native side changes them too
export const stage = Object.fromEntries(STAGE_KEYS.map((key) => [key, signal(undefined)])) as {
    [K in keyof StageState]: Signal<StageState[K] | undefined>;
};
export const $switchesLabels = signal<string[] | null>(null);

for (const key of STAGE_KEYS) {
    ipc.on(`set${capitalize(key)}`, (data) => (stage[key].value = (data as Partial<StageState>)[key]));
}

// Changes a setting of the stage and sends it to the native side
export function setStage<K extends keyof StageState>(key: K, value: StageState[K]) {
    stage[key].value = value;
    void ipc.send(`set${capitalize(key)}`, { [key]: value });
}

export async function loadStage() {
    const { state } = (await ipc.request('getState')) as {
        state: StageState & { switchesLabels: string[] | null };
    };
    batch(() => {
        for (const key of STAGE_KEYS) stage[key].value = state[key] as never;
        $switchesLabels.value = state.switchesLabels;
    });
}
