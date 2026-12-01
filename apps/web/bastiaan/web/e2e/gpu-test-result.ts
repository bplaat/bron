/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// The window.gpuTest of gpu-test.html
export interface GpuTest {
    // What the guest reported at its end, with the display commands of which the page declined some
    done: { passed: number; failed: number; commands: number; declined: number } | null;
    // The CHECK-SCREEN pictures that didn't show what the guest expected
    failedChecks: string[];
}
