/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use alloc::vec::Vec;

use super::packet::Segment;
use crate::{Budget, DecodeError, Result};

struct Arithmetic<'a> {
    data: &'a [u8],
    position: usize,
    interval: u32,
    code: u32,
    count: u32,
    states: [usize; 19],
    mps: [bool; 19],
    raw: bool,
    raw_position: usize,
    raw_current: u8,
    raw_count: u8,
}

impl<'a> Arithmetic<'a> {
    fn new(data: &'a [u8]) -> Self {
        let mut decoder = Self {
            data,
            position: 0,
            interval: 0x8000,
            code: u32::from(data.first().copied().unwrap_or(255)) << 16,
            count: 0,
            states: [0; 19],
            mps: [false; 19],
            raw: false,
            raw_position: 0,
            raw_current: 0,
            raw_count: 0,
        };
        decoder.reset();
        decoder.byte();
        decoder.code <<= 7;
        decoder.count -= 7;
        decoder
    }
    fn reset(&mut self) {
        self.states.fill(0);
        self.mps.fill(false);
        self.states[0] = 4;
        self.states[17] = 3;
        self.states[18] = 46;
    }
    fn byte(&mut self) {
        let current = self.data.get(self.position).copied().unwrap_or(255);
        let next = self.data.get(self.position + 1).copied().unwrap_or(255);
        if current == 255 {
            if next > 0x8f {
                self.code = self.code.wrapping_add(0xff00);
                self.count = 8;
            } else {
                self.position += 1;
                self.code = self.code.wrapping_add(u32::from(next) << 9);
                self.count = 7;
            }
        } else {
            self.position += 1;
            self.code = self.code.wrapping_add(u32::from(next) << 8);
            self.count = 8;
        }
    }
    fn raw_bit(&mut self) -> bool {
        if self.raw_count == 0 {
            let next = self.data.get(self.raw_position).copied().unwrap_or(255);
            if self.raw_current == 255 && next > 0x8f {
                self.raw_current = 255;
                self.raw_count = 8;
            } else {
                self.raw_count = if self.raw_current == 255 { 7 } else { 8 };
                self.raw_current = next;
                self.raw_position += 1;
            }
        }
        self.raw_count -= 1;
        (self.raw_current >> self.raw_count) & 1 != 0
    }
    fn bit(&mut self, context: usize) -> bool {
        if self.raw {
            return self.raw_bit();
        }
        let (qe, nmps, nlps, swap) = STATES[self.states[context]];
        self.interval -= qe;
        let value;
        if self.code >> 16 < qe {
            if self.interval < qe {
                value = self.mps[context];
                self.states[context] = nmps;
            } else {
                value = !self.mps[context];
                if swap {
                    self.mps[context] = !self.mps[context];
                }
                self.states[context] = nlps;
            }
            self.interval = qe;
        } else {
            self.code -= qe << 16;
            if self.interval & 0x8000 != 0 {
                return self.mps[context];
            }
            if self.interval < qe {
                value = !self.mps[context];
                if swap {
                    self.mps[context] = !self.mps[context];
                }
                self.states[context] = nlps;
            } else {
                value = self.mps[context];
                self.states[context] = nmps;
            }
        }
        while self.interval < 0x8000 {
            if self.count == 0 {
                self.byte();
            }
            self.interval <<= 1;
            self.code <<= 1;
            self.count -= 1;
        }
        value
    }
}

struct Samples {
    width: usize,
    height: usize,
    flags: Vec<u8>,
    values: Vec<i64>,
    causal: bool,
}
impl Samples {
    fn neighbour(&self, x: isize, y: isize, origin: usize) -> u8 {
        if x < 0
            || y < 0
            || x >= self.width as isize
            || y >= self.height as isize
            || self.causal && y as usize / 4 > origin / 4
        {
            return 0;
        }
        self.flags[y as usize * self.width + x as usize]
    }
    fn context(&self, x: usize, y: usize, band: usize) -> usize {
        let x = x as isize;
        let yy = y as isize;
        let s = |dx, dy| usize::from(self.neighbour(x + dx, yy + dy, y) & 1);
        let mut h = s(-1, 0) + s(1, 0);
        let mut v = s(0, -1) + s(0, 1);
        let d = s(-1, -1) + s(1, -1) + s(-1, 1) + s(1, 1);
        if band == 3 {
            let sum = h + v;
            if d >= 3 {
                8
            } else if d == 2 {
                if sum > 0 { 7 } else { 6 }
            } else if d == 1 {
                if sum >= 2 {
                    5
                } else if sum == 1 {
                    4
                } else {
                    3
                }
            } else {
                sum.min(2)
            }
        } else {
            if band == 1 {
                core::mem::swap(&mut h, &mut v);
            }
            if h == 2 {
                8
            } else if h == 1 {
                if v > 0 {
                    7
                } else if d > 0 {
                    6
                } else {
                    5
                }
            } else if v == 2 {
                4
            } else if v == 1 {
                3
            } else {
                d.min(2)
            }
        }
    }
    fn sign(&mut self, decoder: &mut Arithmetic<'_>, x: usize, y: usize, plane: usize) {
        let contribution = |dx: isize, dy: isize| {
            let f = self.neighbour(x as isize + dx, y as isize + dy, y);
            if f & 1 == 0 {
                0
            } else if f & 2 == 0 {
                1i32
            } else {
                -1
            }
        };
        let h = (contribution(-1, 0) + contribution(1, 0)).clamp(-1, 1);
        let v = (contribution(0, -1) + contribution(0, 1)).clamp(-1, 1);
        let invert = h < 0 || h == 0 && v < 0;
        let (h, v) = if invert { (-h, -v) } else { (h, v) };
        let context = if h == 0 {
            if v == 0 { 9 } else { 10 }
        } else {
            (12 + v) as usize
        };
        let negative = decoder.bit(context) ^ (invert && !decoder.raw);
        let index = y * self.width + x;
        self.flags[index] |= 1 | if negative { 2 } else { 0 };
        self.values[index] = 3i64 << plane;
    }
}

pub(super) fn decode_codeblock(
    segments: &[Segment],
    size: (usize, usize),
    planes: usize,
    passes: usize,
    band: usize,
    style: u8,
    budget: &mut Budget,
) -> Result<Vec<f64>> {
    let (width, height) = size;
    if planes > 38 || passes > planes * 3 {
        return Err(DecodeError::InvalidData);
    }
    let mut samples = Samples {
        width,
        height,
        flags: budget.zeroed(width * height)?,
        values: budget.zeroed(width * height)?,
        causal: style & 8 != 0,
    };
    let mut decoder = Arithmetic::new(&[]);
    let mut segment_index = 0;
    let mut segment_end = 0;
    for pass in 0..passes {
        if pass == segment_end {
            let segment = segments
                .get(segment_index)
                .ok_or(DecodeError::InvalidData)?;
            let (states, mps) = (decoder.states, decoder.mps);
            decoder = Arithmetic::new(&segment.data);
            decoder.states = states;
            decoder.mps = mps;
            decoder.raw = style & 1 != 0 && pass >= 10 && pass % 3 != 0;
            segment_end += segment.passes;
            segment_index += 1;
        }
        let plane = planes
            .checked_sub(1 + pass.div_ceil(3))
            .ok_or(DecodeError::InvalidData)?;
        let kind = pass % 3;
        for stripe in (0..height).step_by(4) {
            for x in 0..width {
                let mut first = 0;
                if kind == 0
                    && stripe + 4 <= height
                    && (0..4).all(|dy| {
                        samples.flags[(stripe + dy) * width + x] & 5 == 0
                            && samples.context(x, stripe + dy, band) == 0
                    })
                {
                    if !decoder.bit(17) {
                        continue;
                    }
                    first = usize::from(decoder.bit(18)) * 2 + usize::from(decoder.bit(18));
                    samples.sign(&mut decoder, x, stripe + first, plane);
                    first += 1;
                }
                for dy in first..4.min(height - stripe) {
                    let y = stripe + dy;
                    let index = y * width + x;
                    let flags = samples.flags[index];
                    let context = samples.context(x, y, band);
                    match kind {
                        1 if flags & 1 == 0 && context != 0 => {
                            samples.flags[index] |= 4;
                            if decoder.bit(context) {
                                samples.sign(&mut decoder, x, y, plane);
                            }
                        }
                        2 if flags & 1 != 0 && flags & 4 == 0 => {
                            let context = if flags & 8 != 0 {
                                16
                            } else if context == 0 {
                                14
                            } else {
                                15
                            };
                            let delta = 1i64 << plane;
                            samples.values[index] +=
                                if decoder.bit(context) { delta } else { -delta };
                            samples.flags[index] |= 8;
                        }
                        0 if flags & 5 == 0 && decoder.bit(context) => {
                            samples.sign(&mut decoder, x, y, plane);
                        }
                        _ => {}
                    }
                }
            }
        }
        if kind == 0 {
            for f in &mut samples.flags {
                *f &= !4;
            }
            if style & 32 != 0 {
                let mut marker = 0;
                for _ in 0..4 {
                    marker = marker * 2 + u8::from(decoder.bit(18));
                }
                if marker != 10 {
                    return Err(DecodeError::InvalidData);
                }
            }
        }
        if style & 2 != 0 && !decoder.raw {
            decoder.reset();
        }
    }
    let mut out = budget.zeroed::<f64>(width * height)?;
    for ((value, &magnitude), &flags) in out.iter_mut().zip(&samples.values).zip(&samples.flags) {
        *value = if flags & 2 != 0 {
            -(magnitude as f64)
        } else {
            magnitude as f64
        } * 0.5;
    }
    budget.release(samples.flags);
    budget.release(samples.values);
    Ok(out)
}

#[rustfmt::skip]
const STATES: [(u32, usize, usize, bool); 47] = [
    (0x5601,  1,  1, true ), (0x3401,  2,  6, false), (0x1801,  3,  9, false),
    (0x0ac1,  4, 12, false), (0x0521,  5, 29, false), (0x0221, 38, 33, false),
    (0x5601,  7,  6, true ), (0x5401,  8, 14, false), (0x4801,  9, 14, false),
    (0x3801, 10, 14, false), (0x3001, 11, 17, false), (0x2401, 12, 18, false),
    (0x1c01, 13, 20, false), (0x1601, 29, 21, false), (0x5601, 15, 14, true ),
    (0x5401, 16, 14, false), (0x5101, 17, 15, false), (0x4801, 18, 16, false),
    (0x3801, 19, 17, false), (0x3401, 20, 18, false), (0x3001, 21, 19, false),
    (0x2801, 22, 19, false), (0x2401, 23, 20, false), (0x2201, 24, 21, false),
    (0x1c01, 25, 22, false), (0x1801, 26, 23, false), (0x1601, 27, 24, false),
    (0x1401, 28, 25, false), (0x1201, 29, 26, false), (0x1101, 30, 27, false),
    (0x0ac1, 31, 28, false), (0x09c1, 32, 29, false), (0x08a1, 33, 30, false),
    (0x0521, 34, 31, false), (0x0441, 35, 32, false), (0x02a1, 36, 33, false),
    (0x0221, 37, 34, false), (0x0141, 38, 35, false), (0x0111, 39, 36, false),
    (0x0085, 40, 37, false), (0x0049, 41, 38, false), (0x0025, 42, 39, false),
    (0x0015, 43, 40, false), (0x0009, 44, 41, false), (0x0005, 45, 42, false),
    (0x0001, 45, 43, false), (0x5601, 46, 46, false),
];
