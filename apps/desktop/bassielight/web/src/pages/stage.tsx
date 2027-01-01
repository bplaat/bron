/*
 * Copyright (c) 2025 Leonard van der Plaat
 * Copyright (c) 2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { useEffect, useRef } from 'preact/hooks';
import {
    AccountIcon,
    ChartBellCurveCumulativeIcon,
    ChartLinearIcon,
    ChartStepIcon,
    LightbulbOffIcon,
    MusicIcon,
} from '../components/icons.tsx';
import { ipc } from '../ipc.ts';
import { $dmxLive, $switchesLabels, loadStage, setStage, stage } from '../state.ts';
import { capitalize } from '../utils.ts';
import './stage.css';

const COLORS = [0x000000, 0xff0000, 0x00ff00, 0x0000ff, 0xffff00, 0xff00ff, 0x00ffff, 0xffffff];
const SPEEDS = [null, 22, 50, 100, 200, 250, 500, 1000];
const TWEENS = [
    { type: 'direct', icon: ChartStepIcon },
    { type: 'linear', icon: ChartLinearIcon },
    { type: 'ease', icon: ChartBellCurveCumulativeIcon },
];
const MODES = [
    { type: 'black', icon: LightbulbOffIcon },
    { type: 'manual', icon: AccountIcon },
    { type: 'auto', icon: MusicIcon },
];

function TapTempoButton({
    selectedSpeed,
    onSpeedChange,
}: {
    selectedSpeed: number | null;
    onSpeedChange: (ms: number) => void;
}) {
    const taps = useRef<number[]>([]);
    const isSelected = !SPEEDS.includes(selectedSpeed);
    const bpm = isSelected && selectedSpeed ? Math.round(60000 / selectedSpeed) : null;

    return (
        <button
            class={`button is-pill ${isSelected ? 'is-selected' : ''}`}
            onClick={() => {
                const now = window.performance.now();
                if (taps.current.length > 0 && now - taps.current[taps.current.length - 1] > 2000) {
                    taps.current = [];
                }
                taps.current.push(now);
                if (taps.current.length > 4) {
                    taps.current.shift();
                }
                if (taps.current.length > 1) {
                    let sum = 0;
                    for (let i = 1; i < taps.current.length; i++) {
                        sum += taps.current[i] - taps.current[i - 1];
                    }
                    const avg = sum / (taps.current.length - 1);
                    onSpeedChange(Math.round(avg));
                }
            }}
        >
            {bpm ? `${bpm}BPM` : 'BPM'}
        </button>
    );
}

export function StagePage() {
    const currentMode = stage.mode.value;
    const color = stage.color.value;
    const toggleColor = stage.toggleColor.value;
    const toggleTween = stage.toggleTween.value;
    const toggleSpeed = stage.toggleSpeed.value ?? null;
    const strobeSpeed = stage.strobeSpeed.value ?? null;
    const switchesLabels = $switchesLabels.value;
    const switchesToggle = stage.switchesToggle.value ?? [];
    const switchesPress = stage.switchesPress.value ?? [];

    useEffect(() => {
        document.title = 'BassieLight - Stage';
        void loadStage();

        // Start DMX on mount, stop on unmount
        void ipc.send('start');
        $dmxLive.value = true;
        return () => {
            void ipc.send('stop');
            $dmxLive.value = false;
        };
    }, []);

    // Sets one switch of a list
    function setSwitch(key: 'switchesToggle' | 'switchesPress', index: number, value: boolean) {
        const switches = [...(stage[key].peek() ?? [])];
        switches[index] = value;
        setStage(key, switches);
    }

    return (
        <>
            <div class="main">
                <div class="spacer" />

                <div class="buttons is-centered">
                    {MODES.map((mode) => (
                        <button
                            key={mode.type}
                            class={`button is-expanded ${mode.type === currentMode ? 'is-selected' : ''}`}
                            onClick={() => setStage('mode', mode.type)}
                        >
                            <mode.icon />
                            {capitalize(mode.type)}
                        </button>
                    ))}
                </div>
            </div>

            <div class="sidebar">
                <h2 class="title">Color</h2>
                <div class="buttons">
                    {COLORS.map((value) => (
                        <button
                            key={value}
                            class={`swatch ${value === color ? 'is-selected' : ''}`}
                            style={{ backgroundColor: `#${value.toString(16).padStart(6, '0')}` }}
                            onClick={() => setStage('color', value)}
                        />
                    ))}
                </div>

                <h2 class="title">Toggle Color</h2>
                <div class="buttons">
                    {COLORS.map((value) => (
                        <button
                            key={value}
                            class={`swatch ${value === toggleColor ? 'is-selected' : ''}`}
                            style={{ backgroundColor: `#${value.toString(16).padStart(6, '0')}` }}
                            onClick={() => setStage('toggleColor', value)}
                        />
                    ))}
                </div>

                <h2 class="title">Intensity</h2>
                <input
                    class="slider"
                    type="range"
                    min="0"
                    max="1"
                    step="0.01"
                    value={stage.intensity.value ?? 0}
                    onInput={(e) => setStage('intensity', parseFloat((e.target as HTMLInputElement).value))}
                />

                <h2 class="title">Toggle Tween</h2>
                <div class="buttons">
                    {TWEENS.map((tween) => (
                        <button
                            key={tween.type}
                            class={`button ${tween.type === toggleTween ? 'is-selected' : ''}`}
                            onClick={() => setStage('toggleTween', tween.type)}
                            title={capitalize(tween.type)}
                        >
                            <tween.icon />
                        </button>
                    ))}
                </div>

                <h2 class="title">Toggle Speed</h2>
                <div class="buttons">
                    {SPEEDS.map((speed) => (
                        <button
                            key={speed}
                            class={`button is-pill ${speed === toggleSpeed ? 'is-selected' : ''}`}
                            onClick={() => setStage('toggleSpeed', speed)}
                        >
                            {speed == null ? 'Off' : `${speed}ms`}
                        </button>
                    ))}
                    <TapTempoButton
                        selectedSpeed={toggleSpeed}
                        onSpeedChange={(speed) => setStage('toggleSpeed', speed)}
                    />
                </div>

                <h2 class="title">Strobe Speed</h2>
                <div class="buttons">
                    {SPEEDS.map((speed) => (
                        <button
                            key={speed}
                            class={`button is-pill ${speed === strobeSpeed ? 'is-selected' : ''}`}
                            onClick={() => setStage('strobeSpeed', speed)}
                        >
                            {speed == null ? 'Off' : `${speed}ms`}
                        </button>
                    ))}
                    <TapTempoButton
                        selectedSpeed={strobeSpeed}
                        onSpeedChange={(speed) => setStage('strobeSpeed', speed)}
                    />
                </div>

                {switchesLabels && (
                    <>
                        <h2 class="title">Switches</h2>
                        <p class="block">Toggle</p>
                        <div class="buttons">
                            {switchesLabels.map((label, index) => (
                                <button
                                    key={`toggle-${index}`}
                                    class={`button is-pill ${switchesToggle[index] ? 'is-selected' : ''}`}
                                    onClick={() => setSwitch('switchesToggle', index, !switchesToggle[index])}
                                >
                                    {label || `Toggle ${index + 1}`}
                                </button>
                            ))}
                        </div>

                        <p class="block">Press</p>
                        <div class="buttons">
                            {switchesLabels.map((label, index) => (
                                <button
                                    key={`press-${index}`}
                                    class={`button is-pill ${switchesPress[index] ? 'is-selected' : ''}`}
                                    onMouseDown={() => setSwitch('switchesPress', index, true)}
                                    onMouseUp={(event: MouseEvent) => {
                                        setSwitch('switchesPress', index, false);
                                        (event.currentTarget as HTMLElement).blur();
                                    }}
                                >
                                    {label || `Press ${index + 1}`}
                                </button>
                            ))}
                        </div>
                    </>
                )}
            </div>
        </>
    );
}
