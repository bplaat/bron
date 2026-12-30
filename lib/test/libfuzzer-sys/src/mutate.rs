/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Input mutations in the style of libFuzzer and AFL.

/// The SplitMix64 random number generator.
pub(crate) struct Rng(u64);

impl Rng {
    pub(crate) const fn new(seed: u64) -> Self {
        Self(seed)
    }

    pub(crate) const fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// A random number below `n`, which must not be zero.
    pub(crate) const fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    /// A length from one up to `max`, short lengths more likely.
    fn len(&mut self, max: usize) -> usize {
        let max = max.max(1);
        let limit = [4, 16, 64, max][self.below(4)].min(max);
        1 + self.below(limit)
    }
}

/// Values at the edges of integer ranges, sizes and signs.
const INTERESTING: [u64; 16] = [
    0,
    1,
    0x10,
    0x20,
    0x40,
    0x7f,
    0x80,
    0xff,
    0x100,
    0x400,
    0x1000,
    0x7fff,
    0x8000,
    0xffff,
    0x7fff_ffff,
    0xffff_ffff,
];

/// Applies a few random mutations to `data`, splicing in parts of the `corpus` inputs.
pub(crate) fn mutate(rng: &mut Rng, data: &mut Vec<u8>, corpus: &[Vec<u8>], max_len: usize) {
    let count = 1 << rng.below(4);
    for _ in 0..count {
        mutate_once(rng, data, corpus, max_len);
    }
    data.truncate(max_len);
}

fn mutate_once(rng: &mut Rng, data: &mut Vec<u8>, corpus: &[Vec<u8>], max_len: usize) {
    if data.is_empty() {
        let len = rng.len(max_len.min(64));
        data.extend((0..len).map(|_| rng.next() as u8));
        return;
    }
    let pos = rng.below(data.len());
    match rng.below(11) {
        // Flip a bit
        0 => data[pos] ^= 1 << rng.below(8),
        // Set a random byte
        1 => data[pos] = rng.next() as u8,
        // Add or subtract a small number to a byte
        2 => data[pos] = data[pos].wrapping_add(rng.below(35) as u8).wrapping_sub(17),
        // Overwrite with an interesting integer of 1, 2, 4 or 8 bytes in either byte order
        3 => {
            let width = 1 << rng.below(4);
            let value = INTERESTING[rng.below(INTERESTING.len())];
            let value = if rng.below(4) == 0 {
                value.wrapping_neg()
            } else {
                value
            };
            let bytes = if rng.below(2) == 0 {
                value.to_le_bytes()
            } else {
                (value << (64 - width * 8)).to_be_bytes()
            };
            let end = (pos + width).min(data.len());
            data[pos..end].copy_from_slice(&bytes[..end - pos]);
        }
        // Erase bytes
        4 if data.len() > 1 => {
            let len = rng.len(data.len() - pos).min(data.len() - 1);
            data.drain(pos..(pos + len).min(data.len()));
        }
        // Insert a repeated byte
        5 => {
            let len = rng.len(max_len.saturating_sub(data.len()).min(128));
            let byte = if rng.below(2) == 0 {
                rng.next() as u8
            } else {
                data[pos]
            };
            data.splice(pos..pos, std::iter::repeat_n(byte, len));
        }
        // Copy a chunk over another place in the input
        6 => {
            let from = rng.below(data.len());
            let len = rng.len(data.len() - from.max(pos));
            data.copy_within(from..from + len, pos);
        }
        // Insert a chunk of the input at another place
        7 => {
            let from = rng.below(data.len());
            let len = rng.len((data.len() - from).min(max_len.saturating_sub(data.len())));
            let chunk = data[from..from + len].to_vec();
            data.splice(pos..pos, chunk);
        }
        // Insert or overwrite with a chunk of another corpus input
        8 => {
            let other = &corpus[rng.below(corpus.len())];
            if !other.is_empty() {
                let from = rng.below(other.len());
                let len = rng.len(other.len() - from);
                let chunk = &other[from..from + len];
                if rng.below(2) == 0 {
                    data.splice(pos..pos, chunk.iter().copied());
                } else {
                    let end = (pos + len).min(data.len());
                    data[pos..end].copy_from_slice(&chunk[..end - pos]);
                }
            }
        }
        // Replace an ASCII number with an interesting one
        9 => {
            let Some(start) = (pos..data.len()).find(|&i| data[i].is_ascii_digit()) else {
                return;
            };
            let end = (start..data.len())
                .find(|&i| !data[i].is_ascii_digit())
                .unwrap_or(data.len());
            let number = match rng.below(4) {
                0 => INTERESTING[rng.below(INTERESTING.len())].to_string(),
                1 => (rng.next() % 1000).to_string(),
                2 => "18446744073709551616".to_string(),
                _ => {
                    let value = std::str::from_utf8(&data[start..end])
                        .ok()
                        .and_then(|digits| digits.parse::<u64>().ok())
                        .unwrap_or_default();
                    (if rng.below(2) == 0 {
                        value.wrapping_add(1)
                    } else {
                        value.wrapping_sub(1)
                    })
                    .to_string()
                }
            };
            data.splice(start..end, number.into_bytes());
        }
        // Swap two bytes
        _ => {
            let other = rng.below(data.len());
            data.swap(pos, other);
        }
    }
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mutations_stay_within_max_len() {
        let mut rng = Rng::new(1);
        let corpus = vec![b"hello 123 world".to_vec(), Vec::new(), vec![0xff; 300]];
        let mut changed = 0;
        for i in 0..100_000 {
            let mut data = corpus[i % corpus.len()].clone();
            mutate(&mut rng, &mut data, &corpus, 256);
            assert!(data.len() <= 256);
            if data != corpus[i % corpus.len()] {
                changed += 1;
            }
        }
        assert!(
            changed > 90_000,
            "only {changed} mutations changed the input"
        );
    }

    #[test]
    fn rng_is_deterministic() {
        let mut a = Rng::new(42);
        let mut b = Rng::new(42);
        assert!((0..100).all(|_| a.next() == b.next()));
        assert!((0..1000).all(|_| a.below(7) < 7));
    }
}
