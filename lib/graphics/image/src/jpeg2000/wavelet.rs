/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

pub(super) fn floor(value: f64) -> f64 {
    let integer = value as i64;
    if (integer as f64) > value {
        (integer - 1) as f64
    } else {
        integer as f64
    }
}

pub(super) fn inverse_wavelet_line(values: &mut [f64], start: usize, reversible: bool) {
    if values.len() == 1 {
        if start & 1 != 0 {
            values[0] *= 0.5;
        }
        return;
    }
    let neighbour = |values: &[f64], index: usize| {
        let left = if index == 0 { 1 } else { index - 1 };
        let right = if index + 1 == values.len() {
            index - 1
        } else {
            index + 1
        };
        values[left] + values[right]
    };
    let even = start & 1;
    if reversible {
        for i in (even..values.len()).step_by(2) {
            values[i] -= floor((neighbour(values, i) + 2.0) * 0.25);
        }
        for i in ((1 - even)..values.len()).step_by(2) {
            values[i] += floor(neighbour(values, i) * 0.5);
        }
    } else {
        for (i, value) in values.iter_mut().enumerate() {
            *value *= if (i + start) & 1 == 0 {
                1.230_174_104_914_001
            } else {
                1.0 / 1.230_174_104_914_001
            };
        }
        for (parity, coefficient) in [
            (even, 0.443_506_852_043_971),
            (1 - even, 0.882_911_075_530_934),
            (even, -0.052_980_118_572_961),
            (1 - even, -1.586_134_342_059_924),
        ] {
            for i in (parity..values.len()).step_by(2) {
                values[i] -= coefficient * neighbour(values, i);
            }
        }
    }
}
