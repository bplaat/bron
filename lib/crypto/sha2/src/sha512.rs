/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#[rustfmt::skip]
const K: [u64; 80] = [
    0x428a2f98d728ae22, 0x7137449123ef65cd, 0xb5c0fbcfec4d3b2f, 0xe9b5dba58189dbbc,
    0x3956c25bf348b538, 0x59f111f1b605d019, 0x923f82a4af194f9b, 0xab1c5ed5da6d8118,
    0xd807aa98a3030242, 0x12835b0145706fbe, 0x243185be4ee4b28c, 0x550c7dc3d5ffb4e2,
    0x72be5d74f27b896f, 0x80deb1fe3b1696b1, 0x9bdc06a725c71235, 0xc19bf174cf692694,
    0xe49b69c19ef14ad2, 0xefbe4786384f25e3, 0x0fc19dc68b8cd5b5, 0x240ca1cc77ac9c65,
    0x2de92c6f592b0275, 0x4a7484aa6ea6e483, 0x5cb0a9dcbd41fbd4, 0x76f988da831153b5,
    0x983e5152ee66dfab, 0xa831c66d2db43210, 0xb00327c898fb213f, 0xbf597fc7beef0ee4,
    0xc6e00bf33da88fc2, 0xd5a79147930aa725, 0x06ca6351e003826f, 0x142929670a0e6e70,
    0x27b70a8546d22ffc, 0x2e1b21385c26c926, 0x4d2c6dfc5ac42aed, 0x53380d139d95b3df,
    0x650a73548baf63de, 0x766a0abb3c77b2a8, 0x81c2c92e47edaee6, 0x92722c851482353b,
    0xa2bfe8a14cf10364, 0xa81a664bbc423001, 0xc24b8b70d0f89791, 0xc76c51a30654be30,
    0xd192e819d6ef5218, 0xd69906245565a910, 0xf40e35855771202a, 0x106aa07032bbd1b8,
    0x19a4c116b8d2d0c8, 0x1e376c085141ab53, 0x2748774cdf8eeb99, 0x34b0bcb5e19b48a8,
    0x391c0cb3c5c95a63, 0x4ed8aa4ae3418acb, 0x5b9cca4f7763e373, 0x682e6ff3d6b2b8a3,
    0x748f82ee5defb2fc, 0x78a5636f43172f60, 0x84c87814a1f0ab72, 0x8cc702081a6439ec,
    0x90befffa23631e28, 0xa4506cebde82bde9, 0xbef9a3f7b2c67915, 0xc67178f2e372532b,
    0xca273eceea26619c, 0xd186b8c721c0c207, 0xeada7dd6cde0eb1e, 0xf57d4f7fee6ed178,
    0x06f067aa72176fba, 0x0a637dc5a2c898a6, 0x113f9804bef90dae, 0x1b710b35131c471b,
    0x28db77f523047d84, 0x32caab7b40c72493, 0x3c9ebe0a15c9bebc, 0x431d67c49c100d4c,
    0x4cc5d4becb3e42b6, 0x597f299cfc657e2a, 0x5fcb6fab3ad6faec, 0x6c44198c4a475817,
];

/// A SHA-512 hasher
#[derive(Clone)]
pub struct Sha512 {
    state: [u64; 8],
    buffer: [u8; 128],
    length: u128,
}

impl Default for Sha512 {
    fn default() -> Self {
        Self {
            state: [
                0x6a09e667f3bcc908,
                0xbb67ae8584caa73b,
                0x3c6ef372fe94f82b,
                0xa54ff53a5f1d36f1,
                0x510e527fade682d1,
                0x9b05688c2b3e6c1f,
                0x1f83d9abfb41bd6b,
                0x5be0cd19137e2179,
            ],
            buffer: [0; 128],
            length: 0,
        }
    }
}

impl Sha512 {
    /// Create a new SHA-512 hasher
    pub fn new() -> Self {
        Self::default()
    }

    /// Compute the SHA-512 digest of the given data
    pub fn digest(data: impl AsRef<[u8]>) -> [u8; 64] {
        let mut h = Self::new();
        h.update(data);
        h.finalize()
    }

    /// Update the hasher with new data
    pub fn update(&mut self, data: impl AsRef<[u8]>) {
        let mut data = data.as_ref();
        let input_len = data.len();
        let buffer_len = (self.length % 128) as usize;
        if buffer_len != 0 {
            let to_copy = (128 - buffer_len).min(data.len());
            self.buffer[buffer_len..buffer_len + to_copy].copy_from_slice(&data[..to_copy]);
            data = &data[to_copy..];
            if buffer_len + to_copy == 128 {
                let block = self.buffer;
                self.process_blocks(core::slice::from_ref(&block));
            }
        }
        let (blocks, remaining) = data.as_chunks::<128>();
        self.process_blocks(blocks);
        self.buffer[..remaining.len()].copy_from_slice(remaining);
        self.length += input_len as u128;
    }

    /// Finalize the hash and return the digest
    pub fn finalize(mut self) -> [u8; 64] {
        self.finalize_inner()
    }

    /// Finalize the hash, reset the hasher, and return the digest
    pub fn finalize_reset(&mut self) -> [u8; 64] {
        let result = self.finalize_inner();
        *self = Self::default();
        result
    }

    fn finalize_inner(&mut self) -> [u8; 64] {
        let length_bits = self.length * 8;
        let used = (self.length % 128) as usize;
        self.buffer[used] = 0x80;
        self.buffer[used + 1..].fill(0);
        if used >= 112 {
            let block = self.buffer;
            self.process_blocks(core::slice::from_ref(&block));
            self.buffer.fill(0);
        }
        self.buffer[112..].copy_from_slice(&length_bits.to_be_bytes());
        let block = self.buffer;
        self.process_blocks(core::slice::from_ref(&block));
        let mut result = [0u8; 64];
        for (chunk, word) in result.chunks_mut(8).zip(self.state) {
            chunk.copy_from_slice(&word.to_be_bytes());
        }
        result
    }

    #[allow(unsafe_code)]
    fn process_blocks(&mut self, blocks: &[[u8; 128]]) {
        if blocks.is_empty() {
            return;
        }
        if cfg!(all(
            feature = "disable-simd",
            not(feature = "disable-software")
        )) {
            for block in blocks {
                self.process_block_software(block);
            }
            return;
        }
        #[cfg(target_arch = "aarch64")]
        if has_sha512_acceleration() {
            // SAFETY: CPU feature detection confirmed the sha3 CPU feature.
            unsafe { self.process_blocks_aarch64_sha(blocks) };
            return;
        }
        if cfg!(all(
            feature = "disable-software",
            not(feature = "disable-simd")
        )) {
            panic!("SHA-512 SIMD acceleration is unavailable");
        }
        for block in blocks {
            self.process_block_software(block);
        }
    }

    // MARK: Software
    fn process_block_software(&mut self, block: &[u8; 128]) {
        let mut w = [0u64; 80];
        for (word, bytes) in w.iter_mut().zip(block.as_chunks::<8>().0) {
            *word = u64::from_be_bytes(*bytes);
        }
        for i in 16..80 {
            let s0 = w[i - 15].rotate_right(1) ^ w[i - 15].rotate_right(8) ^ (w[i - 15] >> 7);
            let s1 = w[i - 2].rotate_right(19) ^ w[i - 2].rotate_right(61) ^ (w[i - 2] >> 6);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.state;
        for i in 0..80 {
            let s1 = e.rotate_right(14) ^ e.rotate_right(18) ^ e.rotate_right(41);
            let ch = (e & f) ^ (!e & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(28) ^ a.rotate_right(34) ^ a.rotate_right(39);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        for (state, value) in self.state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
            *state = state.wrapping_add(value);
        }
    }

    // MARK: aarch64 SHA
    #[cfg(target_arch = "aarch64")]
    #[target_feature(enable = "sha3")]
    #[allow(unsafe_code)]
    unsafe fn process_blocks_aarch64_sha(&mut self, blocks: &[[u8; 128]]) {
        // SAFETY: The caller verified sha3 feature availability; self.state, K and blocks are properly initialized.
        unsafe {
            use core::arch::aarch64::*;

            // Two rounds with the state word pairs in their current roles
            macro_rules! rounds {
                ($msg:expr, $step:expr, $ab:ident, $cd:ident, $ef:ident, $gh:ident) => {
                    let k = vaddq_u64($msg, vld1q_u64(K.as_ptr().add($step * 2)));
                    let sum = vaddq_u64(vextq_u64(k, k, 1), $gh);
                    let intermediate =
                        vsha512hq_u64(sum, vextq_u64($ef, $gh, 1), vextq_u64($cd, $ef, 1));
                    $gh = vsha512h2q_u64(intermediate, $cd, $ab);
                    $cd = vaddq_u64($cd, intermediate);
                };
            }
            // The next two message schedule words
            macro_rules! schedule {
                ($m0:ident, $m1:ident, $m4:ident, $m5:ident, $m7:ident) => {
                    $m0 = vsha512su1q_u64(vsha512su0q_u64($m0, $m1), $m7, vextq_u64($m4, $m5, 1));
                };
            }

            let mut ab = vld1q_u64(self.state.as_ptr());
            let mut cd = vld1q_u64(self.state.as_ptr().add(2));
            let mut ef = vld1q_u64(self.state.as_ptr().add(4));
            let mut gh = vld1q_u64(self.state.as_ptr().add(6));
            for block in blocks {
                let (ab_save, cd_save, ef_save, gh_save) = (ab, cd, ef, gh);

                // Load and byte-swap the message words in pairs
                let load = |i: usize| {
                    vreinterpretq_u64_u8(vrev64q_u8(vld1q_u8(block.as_ptr().add(i * 16))))
                };
                let (mut m0, mut m1, mut m2, mut m3) = (load(0), load(1), load(2), load(3));
                let (mut m4, mut m5, mut m6, mut m7) = (load(4), load(5), load(6), load(7));

                for group in 0..5 {
                    if group > 0 {
                        schedule!(m0, m1, m4, m5, m7);
                    }
                    rounds!(m0, group * 8, ab, cd, ef, gh);
                    if group > 0 {
                        schedule!(m1, m2, m5, m6, m0);
                    }
                    rounds!(m1, group * 8 + 1, gh, ab, cd, ef);
                    if group > 0 {
                        schedule!(m2, m3, m6, m7, m1);
                    }
                    rounds!(m2, group * 8 + 2, ef, gh, ab, cd);
                    if group > 0 {
                        schedule!(m3, m4, m7, m0, m2);
                    }
                    rounds!(m3, group * 8 + 3, cd, ef, gh, ab);
                    if group > 0 {
                        schedule!(m4, m5, m0, m1, m3);
                    }
                    rounds!(m4, group * 8 + 4, ab, cd, ef, gh);
                    if group > 0 {
                        schedule!(m5, m6, m1, m2, m4);
                    }
                    rounds!(m5, group * 8 + 5, gh, ab, cd, ef);
                    if group > 0 {
                        schedule!(m6, m7, m2, m3, m5);
                    }
                    rounds!(m6, group * 8 + 6, ef, gh, ab, cd);
                    if group > 0 {
                        schedule!(m7, m0, m3, m4, m6);
                    }
                    rounds!(m7, group * 8 + 7, cd, ef, gh, ab);
                }

                ab = vaddq_u64(ab, ab_save);
                cd = vaddq_u64(cd, cd_save);
                ef = vaddq_u64(ef, ef_save);
                gh = vaddq_u64(gh, gh_save);
            }
            vst1q_u64(self.state.as_mut_ptr(), ab);
            vst1q_u64(self.state.as_mut_ptr().add(2), cd);
            vst1q_u64(self.state.as_mut_ptr().add(4), ef);
            vst1q_u64(self.state.as_mut_ptr().add(6), gh);
        }
    }
}

// MARK: Digest impl
impl digest::Digest for Sha512 {
    const BLOCK_SIZE: usize = 128;
    type Output = [u8; 64];

    fn update(&mut self, data: &[u8]) {
        self.update(data);
    }

    fn finalize_reset(&mut self) -> Self::Output {
        self.finalize_reset()
    }

    fn finalize(self) -> Self::Output {
        Sha512::finalize(self)
    }
}

// MARK: CPU features
// Rust has no sha512 feature, its sha3 feature covers the SHA-512 instructions (FEAT_SHA512) and FEAT_SHA3
#[cfg(all(target_arch = "aarch64", any(test, feature = "std")))]
fn has_sha512_acceleration() -> bool {
    std::arch::is_aarch64_feature_detected!("sha3")
}

#[cfg(all(target_arch = "aarch64", not(any(test, feature = "std"))))]
const fn has_sha512_acceleration() -> bool {
    cfg!(target_feature = "sha3")
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    fn to_hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn test_sha512() {
        let test_cases = [
            (
                "",
                "cf83e1357eefb8bdf1542850d66d8007d620e4050b5715dc83f4a921d36ce9ce47d0d13c5d85f2b0ff8318d2877eec2f63b931bd47417a81a538327af927da3e",
            ),
            (
                "abc",
                "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f",
            ),
            (
                "abcdefghbcdefghicdefghijdefghijkefghijklfghijklmghijklmnhijklmnoijklmnopjklmnopqklmnopqrlmnopqrsmnopqrstnopqrstu",
                "8e959b75dae313da8cf4f72814fc143f8f7779c6eb9f7fa17299aeadb6889018501d289e4900f7e4331b99dec4b5433ac7d329eeb6dd26545e96e55b874be909",
            ),
        ];
        for (input, expected) in test_cases {
            assert_eq!(to_hex(&Sha512::digest(input)), expected, "input: {input}");
        }
    }

    #[test]
    fn test_sha512_padding_boundaries() {
        // One padding block below 112 bytes, two from 112 bytes, around one and two blocks
        let test_cases = [
            (
                111,
                "fa9121c7b32b9e01733d034cfc78cbf67f926c7ed83e82200ef86818196921760b4beff48404df811b953828274461673c68d04e297b0eb7b2b4d60fc6b566a2",
            ),
            (
                112,
                "c01d080efd492776a1c43bd23dd99d0a2e626d481e16782e75d54c2503b5dc32bd05f0f1ba33e568b88fd2d970929b719ecbb152f58f130a407c8830604b70ca",
            ),
            (
                127,
                "828613968b501dc00a97e08c73b118aa8876c26b8aac93df128502ab360f91bab50a51e088769a5c1eff4782ace147dce3642554199876374291f5d921629502",
            ),
            (
                128,
                "b73d1929aa615934e61a871596b3f3b33359f42b8175602e89f7e06e5f658a243667807ed300314b95cacdd579f3e33abdfbe351909519a846d465c59582f321",
            ),
            (
                129,
                "4f681e0bd53cda4b5a2041cc8a06f2eabde44fb16c951fbd5b87702f07aeab611565b19c47fde30587177ebb852e3971bbd8d3fd30da18d71037dfbd98420429",
            ),
            (
                239,
                "52c853cb8d907f3d4d6b889beb027985d7c273486d75f8baf26f80d24e90c74c6c3de3e22131582380a7d14d43f2941a31385439cd6ddc469f628015e50bf286",
            ),
            (
                240,
                "4c296d90c61052a62ffb1dd196f1b7b09373b1f93e71836baebf89690546b7595684dbe9467a8e484fa0d1094272b4344a7c24f5fee8daedeb0bf549c985ab5f",
            ),
            (
                255,
                "d8b5a659e365f704ab114ae7079a8da24fb9997b3052a4a63b37d654652bad6fbdd2b52d737e20a9d5ac3c5831d6afdd32ff737a3dd95269d2793bc2aa850aab",
            ),
            (
                256,
                "6a9169eb662f136d87374070e8828b3e615a7eca32a89446e9225b02832709be095e635c824a2bb70213ba2ea0ababac0809827843992c851903b7ac0c136699",
            ),
        ];
        for (len, expected) in test_cases {
            assert_eq!(
                to_hex(&Sha512::digest(vec![b'a'; len])),
                expected,
                "len={len}"
            );
        }
        assert_eq!(
            to_hex(&Sha512::digest((0..=255).collect::<Vec<u8>>())),
            "1e7b80bc8edc552c8feeb2780e111477e5bc70465fac1a77b29b35980c3f0ce4a036a6c9462036824bd56801e62af7e9feba5c22ed8a5af877bf7de117dcac6d"
        );
    }

    #[test]
    fn test_sha512_chunked() {
        let input = (0..1000).map(|i| i as u8).collect::<Vec<_>>();
        let expected = Sha512::digest(&input);
        let mut hasher = Sha512::new();
        for chunk_size in [1, 7, 111, 112, 127, 128, 129, 256, 300] {
            for chunk in input.chunks(chunk_size) {
                hasher.update(chunk);
                hasher.update([]);
            }
            // finalize_reset leaves a fresh hasher for the next chunk size
            assert_eq!(hasher.finalize_reset(), expected, "chunk_size={chunk_size}");
        }
        assert_eq!(hasher.finalize(), Sha512::digest([]));
    }

    #[test]
    fn test_sha512_split_points() {
        // Every split of a three block input, so the buffer is partly filled at each offset
        let input = (0..384).map(|i| (i * 31 + 5) as u8).collect::<Vec<_>>();
        let expected = Sha512::digest(&input);
        for split in 0..=input.len() {
            let mut hasher = Sha512::new();
            hasher.update(&input[..split]);
            hasher.update(&input[split..]);
            assert_eq!(hasher.finalize(), expected, "split={split}");
        }
    }

    #[test]
    fn test_sha512_digest_trait() {
        fn digest<D: digest::Digest>(data: &[u8]) -> D::Output {
            let mut hasher = D::default();
            hasher.update(data);
            let output = hasher.finalize_reset();
            hasher.update(data);
            assert_eq!(hasher.finalize().as_ref(), output.as_ref());
            output
        }
        assert_eq!(<Sha512 as digest::Digest>::BLOCK_SIZE, 128);
        assert_eq!(digest::<Sha512>(b"abc"), Sha512::digest(b"abc"));
    }

    #[test]
    fn test_sha512_million_a() {
        let input = vec![b'a'; 1_000_000];
        assert_eq!(
            to_hex(&Sha512::digest(&input)),
            "e718483d0ce769644e2e42c7bc15b4638e1f98b13b2044285632a803afa973ebde0ff244877ea60a4cb0432ce577c31beb009c5c2c49aa2e4eadb217ad8cc09b"
        );
    }

    #[test]
    fn test_sha512_accelerated_matches_software() {
        // Every Apple Silicon CPU has the SHA-512 instructions, so the hardware path is tested there
        #[cfg(all(target_arch = "aarch64", target_os = "macos"))]
        assert!(has_sha512_acceleration());

        let input = (0..4096).map(|i| (i * 7 + 3) as u8).collect::<Vec<_>>();
        let (blocks, _) = input.as_chunks::<128>();
        let mut software = Sha512::new();
        for block in blocks {
            software.process_block_software(block);
        }

        // All blocks in one call keep the state in registers, single calls store it between blocks
        let mut dispatched = Sha512::new();
        dispatched.process_blocks(blocks);
        assert_eq!(software.state, dispatched.state);
        let mut dispatched = Sha512::new();
        for block in blocks {
            dispatched.process_blocks(core::slice::from_ref(block));
        }
        assert_eq!(software.state, dispatched.state);

        // Blocks of zeros and ones reach the extreme values of every message word
        for byte in [0x00, 0xff] {
            let block = [byte; 128];
            let mut software = Sha512::new();
            software.process_block_software(&block);
            let mut dispatched = Sha512::new();
            dispatched.process_blocks(&[block]);
            assert_eq!(software.state, dispatched.state, "byte={byte:#x}");
        }
    }

    #[cfg(target_arch = "aarch64")]
    #[test]
    #[allow(unsafe_code)]
    fn test_sha512_aarch64_matches_software() {
        if !has_sha512_acceleration() {
            return;
        }
        let input = (0..1024).map(|i| (i * 13 + 1) as u8).collect::<Vec<_>>();
        let (blocks, _) = input.as_chunks::<128>();
        let mut software = Sha512::new();
        for block in blocks {
            software.process_block_software(block);
        }
        let mut hardware = Sha512::new();
        // SAFETY: CPU feature detection confirmed the sha3 CPU feature.
        unsafe { hardware.process_blocks_aarch64_sha(blocks) };
        assert_eq!(software.state, hardware.state);
    }
}
