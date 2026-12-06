# libfuzzer-sys

A minimal replacement for the [libfuzzer-sys](https://crates.io/crates/libfuzzer-sys) crate. It is
a small, std-only fuzzer that runs on stable Rust with the `fuzz_target!` macro of libfuzzer-sys,
and has no dependencies.

A fuzz target is a test target without the default harness in a crate's `fuzz` folder:

```toml
[dev-dependencies]
libfuzzer-sys = "0.4"

[[test]]
name = "fuzz_decode"
path = "fuzz/decode.rs"
harness = false
```

```rust,ignore
#![allow(missing_docs)]

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    let _ = image::decode(data);
});
```

Unlike libFuzzer the target file has no `#![no_main]`, the macro writes the `main` function.

Every test run, also with `cargo nextest`, replays the inputs in `fuzz/corpus/<name>` and fuzzes for
a second with a fixed seed. `cargo xtask fuzz [package] [seconds]` fuzzes longer with coverage
guidance, and the address sanitizer when the nightly toolchain is installed.

The fuzzer mutates the corpus inputs. When the target is built with the SanitizerCoverage flags
below it is coverage guided: inputs that reach new code or hit counts join the corpus. Without them
it only mutates the seed inputs.

```sh
-Cpasses=sancov-module -Cllvm-args=-sanitizer-coverage-level=3 -Cllvm-args=-sanitizer-coverage-inline-8bit-counters
```

Build with `--target` set to the host so the flags don't reach build scripts and proc macros.

Inputs that panic, take longer than the timeout or allocate more than the memory limit are saved
in `fuzz/artifacts/<name>`, a panicking input is also minimized. Add an input to the corpus to keep
it as a regression test once its bug is fixed.

Optional arguments after `--`, in the libFuzzer style:

- Files run only those inputs, folders replace the default corpus folder.
- `-max_total_time=60` fuzzes for 60 seconds (default: 1), `-runs=10000` stops after that many
  inputs.
- `-seed=1` sets the random seed (default: 0).
- `-max_len=4096` sets the maximum input length (default: 4096 or the longest corpus input).
- `-timeout=10` sets the seconds one input may run (default: 10).
- `-malloc_limit_mb=2048` sets the memory the target may allocate (default: 2048).
