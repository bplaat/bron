/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![doc = include_str!("../README.md")]

use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use std::{env, fs, process};

pub use crate::alloc::Allocator;
use crate::coverage::Coverage;
use crate::mutate::Rng;

mod alloc;
mod coverage;
mod monitor;
mod mutate;

/// The test name reported to libtest compatible runners like nextest.
const TEST_NAME: &str = "fuzz";

/// Defines the `main` function of a fuzz target, which runs the closure on every input.
#[macro_export]
macro_rules! fuzz_target {
    (|$data:ident| $body:expr) => {
        $crate::fuzz_target!(|$data: &[u8]| $body);
    };
    (|$data:ident: &[u8]| $body:expr) => {
        #[global_allocator]
        static ALLOCATOR: $crate::Allocator = $crate::Allocator;

        fn main() {
            $crate::run(
                $crate::Target {
                    package: env!("CARGO_PKG_NAME"),
                    test: env!("CARGO_CRATE_NAME"),
                    manifest_dir: env!("CARGO_MANIFEST_DIR"),
                    file: file!(),
                },
                |$data: &[u8]| {
                    $body;
                },
            );
        }
    };
}

/// Where a fuzz target lives, filled in by [`fuzz_target!`].
#[doc(hidden)]
pub struct Target {
    pub package: &'static str,
    pub test: &'static str,
    pub manifest_dir: &'static str,
    pub file: &'static str,
}

impl Target {
    fn folder(&self, kind: &str) -> PathBuf {
        let name = Path::new(self.file)
            .file_stem()
            .map_or_else(|| self.test.into(), |stem| stem.to_owned());
        Path::new(self.manifest_dir)
            .join("fuzz")
            .join(kind)
            .join(name)
    }
}

// MARK: Options
struct Options {
    runs: Option<u64>,
    max_total_time: Duration,
    seed: u64,
    max_len: Option<usize>,
    timeout: Duration,
    malloc_limit: usize,
    files: Vec<PathBuf>,
    folders: Vec<PathBuf>,
    list: bool,
    ignored: bool,
    filtered_out: bool,
}

impl Options {
    fn parse(mut args: impl Iterator<Item = String>) -> Result<Self, String> {
        let mut options = Self {
            runs: None,
            max_total_time: Duration::from_secs(1),
            seed: 0,
            max_len: None,
            timeout: Duration::from_secs(10),
            malloc_limit: 2048 << 20,
            files: Vec::new(),
            folders: Vec::new(),
            list: false,
            ignored: false,
            filtered_out: false,
        };
        let mut filters = Vec::new();
        let mut exact = false;
        while let Some(arg) = args.next() {
            if let Some((key, value)) = arg
                .strip_prefix('-')
                .filter(|flag| !flag.starts_with('-'))
                .and_then(|flag| flag.split_once('='))
            {
                let number = || {
                    value
                        .parse::<u64>()
                        .map_err(|_| format!("invalid value for -{key}: {value}"))
                };
                match key {
                    "runs" => options.runs = Some(number()?),
                    "max_total_time" => options.max_total_time = Duration::from_secs(number()?),
                    "seed" => options.seed = number()?,
                    "max_len" => options.max_len = Some(number()? as usize),
                    "timeout" => options.timeout = Duration::from_secs(number()?.max(1)),
                    "malloc_limit_mb" => options.malloc_limit = (number()? as usize) << 20,
                    _ => return Err(format!("unknown flag: {arg}")),
                }
                continue;
            }
            // libtest arguments passed by cargo test and nextest
            match arg.as_str() {
                "--list" => options.list = true,
                "--ignored" => options.ignored = true,
                "--exact" => exact = true,
                "--skip" => {
                    if args.next().is_some_and(|skip| TEST_NAME.contains(&skip)) {
                        options.filtered_out = true;
                    }
                }
                "--format" | "--test-threads" | "--color" | "--logfile" | "-Z" => {
                    args.next();
                }
                _ if arg.starts_with('-') => {}
                _ => {
                    let path = PathBuf::from(&arg);
                    if path.is_dir() {
                        options.folders.push(path);
                    } else if path.is_file() {
                        options.files.push(path);
                    } else {
                        filters.push(arg);
                    }
                }
            }
        }
        if !filters.is_empty()
            && !filters.iter().any(|filter| {
                if exact {
                    filter == TEST_NAME
                } else {
                    TEST_NAME.contains(filter.as_str())
                }
            })
        {
            options.filtered_out = true;
        }
        Ok(options)
    }
}

// MARK: Runner
/// Runs a fuzz target with the command line arguments, called by [`fuzz_target!`].
#[doc(hidden)]
pub fn run(target: Target, function: impl Fn(&[u8])) {
    let options = Options::parse(env::args().skip(1)).unwrap_or_else(|error| {
        eprintln!("error: {error}");
        process::exit(2);
    });
    if options.list {
        if !options.ignored {
            println!("{TEST_NAME}: test");
        }
        return;
    }
    if options.ignored || options.filtered_out {
        return;
    }

    monitor::start(
        target.folder("artifacts"),
        format!("cargo test -p {} --test {} --", target.package, target.test),
        options.timeout,
    );
    alloc::set_limit(options.malloc_limit);
    let mut fuzzer = Fuzzer {
        function,
        coverage: Coverage::new(),
        corpus: Vec::new(),
        runs: 0,
        save_crashes: options.files.is_empty(),
    };

    // Replay only the given files, they are saved already
    if !options.files.is_empty() {
        for file in &options.files {
            let input = read_input(file);
            fuzzer.execute(&input);
            println!("{}: ok", file.display());
        }
        return;
    }

    // Replay the corpus, every input stays a seed
    let folders = if options.folders.is_empty() {
        vec![target.folder("corpus")]
    } else {
        options.folders.clone()
    };
    let mut seeds = Vec::new();
    for folder in &folders {
        collect_files(folder, &mut seeds);
    }
    seeds.sort();
    for seed in &seeds {
        let input = read_input(seed);
        fuzzer.execute(&input);
        fuzzer.corpus.push(input);
    }
    if fuzzer.corpus.is_empty() {
        fuzzer.execute(&[]);
        fuzzer.corpus.push(Vec::new());
    }
    let max_len = options.max_len.unwrap_or_else(|| {
        fuzzer
            .corpus
            .iter()
            .map(Vec::len)
            .max()
            .unwrap_or_default()
            .max(4096)
    });
    println!(
        "Fuzzing {} from {} inputs with seed {}, {}",
        target.test,
        fuzzer.corpus.len(),
        options.seed,
        match fuzzer.coverage.edges() {
            0 => "without coverage (use cargo xtask fuzz for guidance)".to_string(),
            edges => format!("coverage guided over {edges} edges"),
        }
    );

    // Mutate corpus inputs until the time or runs are used up
    let mut rng = Rng::new(options.seed);
    let start = Instant::now();
    let mut last_status = start;
    let mut input = Vec::new();
    while options.runs.map_or_else(
        || start.elapsed() < options.max_total_time,
        |runs| fuzzer.runs < runs,
    ) {
        let index = rng.below(fuzzer.corpus.len());
        input.clone_from(&fuzzer.corpus[index]);
        mutate::mutate(&mut rng, &mut input, &fuzzer.corpus, max_len);
        if fuzzer.execute(&input) {
            fuzzer.corpus.push(input.clone());
        }
        if last_status.elapsed() >= Duration::from_secs(5) {
            last_status = Instant::now();
            fuzzer.status(start);
        }
    }
    if last_status.elapsed() >= Duration::from_millis(100) {
        fuzzer.status(start);
    }
}

struct Fuzzer<F> {
    function: F,
    coverage: Coverage,
    corpus: Vec<Vec<u8>>,
    runs: u64,
    save_crashes: bool,
}

impl<F: Fn(&[u8])> Fuzzer<F> {
    /// Runs one input, returns whether it reached new coverage.
    fn execute(&mut self, input: &[u8]) -> bool {
        self.runs += 1;
        monitor::begin(input);
        self.coverage.reset();
        let result = panic::catch_unwind(AssertUnwindSafe(|| (self.function)(input)));
        let new_coverage = self.coverage.update();
        monitor::end();
        if result.is_err() {
            if !self.save_crashes {
                process::exit(1);
            }
            monitor::report("crash", input);
            let minimized = self.minimize(input);
            if minimized.len() < input.len() {
                monitor::report("minimized", &minimized);
            }
            process::exit(1);
        }
        new_coverage
    }

    /// Removes ever smaller chunks while the input keeps panicking.
    fn minimize(&self, input: &[u8]) -> Vec<u8> {
        let deadline = Instant::now() + Duration::from_secs(10);
        let hook = panic::take_hook();
        panic::set_hook(Box::new(|_| {}));
        let mut best = input.to_vec();
        let mut chunk = best.len() / 2;
        while chunk > 0 && Instant::now() < deadline {
            let mut offset = 0;
            while offset < best.len() && Instant::now() < deadline {
                let mut candidate = best.clone();
                candidate.drain(offset..(offset + chunk).min(best.len()));
                monitor::begin(&candidate);
                let panicked =
                    panic::catch_unwind(AssertUnwindSafe(|| (self.function)(&candidate))).is_err();
                monitor::end();
                if panicked {
                    best = candidate;
                } else {
                    offset += chunk;
                }
            }
            chunk /= 2;
        }
        panic::set_hook(hook);
        best
    }

    fn status(&self, start: Instant) {
        let elapsed = start.elapsed().as_secs_f64();
        let mut status = format!(
            "#{} in {elapsed:.0}s ({:.0}/s)",
            self.runs,
            self.runs as f64 / elapsed.max(0.001)
        );
        if self.coverage.edges() != 0 {
            status += &format!(
                ", coverage: {}, corpus: {}",
                self.coverage.features(),
                self.corpus.len()
            );
        }
        println!("{status}");
    }
}

fn read_input(path: &Path) -> Vec<u8> {
    fs::read(path).unwrap_or_else(|error| {
        eprintln!("error: can't read {}: {error}", path.display());
        process::exit(2);
    })
}

fn collect_files(folder: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_files(&path, files);
        } else if !entry.file_name().to_string_lossy().starts_with('.') {
            files.push(path);
        }
    }
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Options {
        Options::parse(args.iter().map(ToString::to_string)).expect("valid arguments")
    }

    #[test]
    fn parses_libfuzzer_and_libtest_arguments() {
        let options = parse(&["-runs=5", "-seed=7", "--format", "terse", "--list"]);
        assert_eq!(options.runs, Some(5));
        assert_eq!(options.seed, 7);
        assert!(options.list && !options.filtered_out);
        assert!(!parse(&["fuzz", "--exact", "--nocapture"]).filtered_out);
        assert!(!parse(&["fu"]).filtered_out);
        assert!(parse(&["fu", "--exact"]).filtered_out);
        assert!(parse(&["other_test"]).filtered_out);
        assert!(parse(&["--skip", "fuzz"]).filtered_out);
        assert!(Options::parse(["-unknown=1".to_string()].into_iter()).is_err());
    }
}
