/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Runs jobs in parallel, with progress bars on a terminal and plain lines otherwise.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, IsTerminal, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};
use std::{panic, thread};

use anyhow::{Context, Result, bail};

use crate::process::display_command;

const BAR_WIDTH: usize = 20;
const REDRAW_INTERVAL: Duration = Duration::from_millis(250);
const DEFAULT_TERMINAL_WIDTH: usize = 120;
// The lines of the log of a failed job to print on a terminal, where the whole log is a file away
const FAILED_LOG_LINES: usize = 100;

/// Named commands that run one after another, in parallel with the other jobs.
pub(crate) struct Job {
    name: String,
    commands: Vec<Command>,
}

impl Job {
    pub(crate) fn new(
        name: impl Into<String>,
        commands: impl IntoIterator<Item = Command>,
    ) -> Self {
        Self {
            name: name.into(),
            commands: commands.into_iter().collect(),
        }
    }
}

struct JobState {
    name: String,
    log: PathBuf,
    estimate: Option<Duration>,
    finished: Option<(Duration, bool)>,
}

/// Runs the jobs in parallel, with the output of each in its own log file in `log_dir`, and
/// prints the logs of the jobs that failed, only their ends on a terminal. The progress bars estimate how long each job takes
/// from its duration in the last run.
pub(crate) fn run_parallel(jobs: Vec<Job>, log_dir: &Path) -> Result<()> {
    fs::create_dir_all(log_dir)
        .with_context(|| format!("failed to create {}", log_dir.display()))?;
    let timings_path = log_dir.join("timings.txt");
    let mut timings = read_timings(&timings_path);
    #[cfg(windows)]
    let ansi = enable_ansi_support::enable_ansi_support().is_ok();
    #[cfg(not(windows))]
    let ansi = true;
    let tty = io::stdout().is_terminal() && ansi;
    let states = Mutex::new(
        jobs.iter()
            .map(|job| JobState {
                name: job.name.clone(),
                log: log_dir.join(format!("{}.log", job.name)),
                estimate: timings.get(&job.name).copied(),
                finished: None,
            })
            .collect::<Vec<_>>(),
    );

    let start = Instant::now();
    let results = thread::scope(|scope| {
        let states = &states;
        let handles = jobs
            .into_iter()
            .enumerate()
            .map(|(index, job)| {
                scope.spawn(move || {
                    let log = lock(states)[index].log.clone();
                    if !tty {
                        println!("Started {}", job.name);
                    }
                    let result = run_job(job.commands, &log, tty);
                    let elapsed = start.elapsed();
                    if !tty {
                        let status = if result.is_ok() { "done" } else { "FAILED" };
                        println!("[{}] {status} {}", format_duration(elapsed), job.name);
                    }
                    lock(states)[index].finished = Some((elapsed, result.is_ok()));
                    result
                })
            })
            .collect::<Vec<_>>();
        if tty {
            scope.spawn(move || render(states, start));
        }
        handles
            .into_iter()
            .map(|handle| {
                handle
                    .join()
                    .unwrap_or_else(|panic| panic::resume_unwind(panic))
            })
            .collect::<Vec<_>>()
    });

    let states = states.into_inner().unwrap_or_else(PoisonError::into_inner);
    let mut failed = Vec::new();
    for (state, result) in states.iter().zip(results) {
        match (result, state.finished) {
            (Ok(()), Some((elapsed, _))) => {
                timings.insert(state.name.clone(), elapsed);
            }
            (Err(error), _) => {
                let log = fs::read_to_string(&state.log).unwrap_or_default();
                let lines = log.lines().collect::<Vec<_>>();
                let shown = if tty {
                    &lines[lines.len().saturating_sub(FAILED_LOG_LINES)..]
                } else {
                    &lines[..]
                };
                eprintln!(
                    "\n==> {} failed: {error:#}, log {}:\n{}",
                    state.name,
                    state.log.display(),
                    shown.join("\n")
                );
                failed.push(state.name.as_str());
            }
            (Ok(()), None) => {}
        }
    }
    write_timings(&timings_path, &timings)?;
    if !failed.is_empty() {
        bail!("jobs failed: {}", failed.join(", "));
    }
    Ok(())
}

fn run_job(commands: Vec<Command>, log: &Path, color: bool) -> Result<()> {
    let mut file =
        File::create(log).with_context(|| format!("failed to create {}", log.display()))?;
    for mut command in commands {
        let label = display_command(&command);
        writeln!(file, "$ {label}")?;
        if color {
            command
                .env("CARGO_TERM_COLOR", "always")
                .env("FORCE_COLOR", "1");
        }
        let start = Instant::now();
        let status = command
            .stdout(file.try_clone()?)
            .stderr(file.try_clone()?)
            .status()
            .with_context(|| format!("failed to start {label}"))?;
        writeln!(file, "[{}] {label}", format_duration(start.elapsed()))?;
        if !status.success() {
            bail!("command failed with {status}: {label}");
        }
    }
    Ok(())
}

fn lock(states: &Mutex<Vec<JobState>>) -> std::sync::MutexGuard<'_, Vec<JobState>> {
    states.lock().unwrap_or_else(PoisonError::into_inner)
}

// MARK: Rendering
fn render(states: &Mutex<Vec<JobState>>, start: Instant) {
    let mut lines_drawn = 0;
    for tick in 0.. {
        let width = terminal_size::terminal_size()
            .map_or(DEFAULT_TERMINAL_WIDTH, |(width, _)| usize::from(width.0));
        let states = lock(states);
        let elapsed = start.elapsed();
        let mut out = String::new();
        if lines_drawn > 0 {
            out.push_str(&format!("\x1b[{lines_drawn}A"));
        }
        let name_width = states
            .iter()
            .map(|state| state.name.len())
            .max()
            .unwrap_or(0);
        for state in states.iter() {
            out.push_str("\x1b[2K\r");
            out.push_str(&job_line(state, elapsed, tick, name_width, width));
            out.push('\n');
        }
        out.push_str("\x1b[2K\r");
        out.push_str(&footer(&states, elapsed));
        out.push('\n');
        lines_drawn = states.len() + 1;
        let all_finished = states.iter().all(|state| state.finished.is_some());
        drop(states);

        let mut stdout = io::stdout().lock();
        _ = stdout.write_all(out.as_bytes());
        _ = stdout.flush();
        if all_finished {
            break;
        }
        drop(stdout);
        thread::sleep(REDRAW_INTERVAL);
    }
}

fn job_line(
    state: &JobState,
    elapsed: Duration,
    tick: usize,
    name_width: usize,
    width: usize,
) -> String {
    let (bar, status, time) = match state.finished {
        Some((elapsed, true)) => (
            format!("\x1b[32m{}\x1b[0m", progress_bar(1.0)),
            "\x1b[32m  ok\x1b[0m".to_owned(),
            format_duration(elapsed),
        ),
        Some((elapsed, false)) => (
            format!("\x1b[31m{}\x1b[0m", progress_bar(1.0)),
            "\x1b[31mFAIL\x1b[0m".to_owned(),
            format_duration(elapsed),
        ),
        None => match state.estimate {
            Some(estimate) => {
                let fraction = (elapsed.as_secs_f64() / estimate.as_secs_f64()).min(0.99);
                (
                    progress_bar(fraction),
                    format!("{:>3}%", (fraction * 100.0) as u32),
                    format!(
                        "{} / ~{}",
                        format_duration(elapsed),
                        format_duration(estimate)
                    ),
                )
            }
            None => (
                bouncing_bar(tick),
                "    ".to_owned(),
                format_duration(elapsed),
            ),
        },
    };
    let prefix = format!("{:<name_width$}  {bar}  {status}  {time:<15}", state.name);
    // Fill the rest of the line, without wrapping, with what the job is doing
    let used = strip_ansi(&prefix).chars().count() + 2;
    if state.finished.is_some() || width <= used + 1 {
        return prefix;
    }
    format!(
        "{prefix}  \x1b[2m{}\x1b[0m",
        truncate(&last_line(&state.log), width - used - 1)
    )
}

fn footer(states: &[JobState], elapsed: Duration) -> String {
    let done = states
        .iter()
        .filter(|state| state.finished.is_some())
        .count();
    let failed = states
        .iter()
        .filter(|state| matches!(state.finished, Some((_, false))))
        .count();
    let mut footer = format!(
        "Done: {done}/{}  Failed: {failed}  Elapsed: {}",
        states.len(),
        format_duration(elapsed)
    );
    let remaining = states
        .iter()
        .filter(|state| state.finished.is_none())
        .map(|state| {
            state
                .estimate
                .map(|estimate| estimate.saturating_sub(elapsed))
        })
        .collect::<Option<Vec<_>>>()
        .and_then(|remaining| remaining.into_iter().max());
    if let Some(remaining) = remaining {
        footer.push_str(&format!("  Left: ~{}", format_duration(remaining)));
    }
    footer
}

fn progress_bar(fraction: f64) -> String {
    let filled = ((fraction * BAR_WIDTH as f64).round() as usize).min(BAR_WIDTH);
    let mut bar = String::with_capacity(BAR_WIDTH + 2);
    bar.push('[');
    if filled > 0 {
        bar.push_str(&"=".repeat(filled - 1));
        bar.push(if filled == BAR_WIDTH { '=' } else { '>' });
    }
    bar.push_str(&"-".repeat(BAR_WIDTH - filled));
    bar.push(']');
    bar
}

// A marker that bounces between the ends of the bar, for a job without an estimate
fn bouncing_bar(tick: usize) -> String {
    const MARKER: &str = "<=>";
    let span = BAR_WIDTH - MARKER.len();
    let position = tick % (span * 2);
    let position = if position > span {
        span * 2 - position
    } else {
        position
    };
    format!(
        "[{}{MARKER}{}]",
        "-".repeat(position),
        "-".repeat(span - position)
    )
}

fn format_duration(duration: Duration) -> String {
    let seconds = duration.as_secs_f64();
    if seconds < 60.0 {
        format!("{seconds:.1}s")
    } else {
        let seconds = duration.as_secs();
        format!("{}m{:02}s", seconds / 60, seconds % 60)
    }
}

fn truncate(text: &str, max: usize) -> &str {
    match text.char_indices().nth(max) {
        Some((index, _)) => &text[..index],
        None => text,
    }
}

// The last line of a log without its color codes, for showing what a job is doing
fn last_line(log: &Path) -> String {
    const TAIL: u64 = 4096;
    let mut tail = String::new();
    if let Ok(mut file) = File::open(log) {
        let length = file.metadata().map_or(0, |metadata| metadata.len());
        _ = file.seek(SeekFrom::Start(length.saturating_sub(TAIL)));
        let mut bytes = Vec::new();
        _ = file.read_to_end(&mut bytes);
        tail = String::from_utf8_lossy(&bytes).into_owned();
    }
    tail.split(['\n', '\r'])
        .map(|line| strip_ansi(line).trim().to_owned())
        .rfind(|line| !line.is_empty())
        .unwrap_or_default()
}

fn strip_ansi(text: &str) -> String {
    let mut stripped = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(char) = chars.next() {
        if char == '\x1b' {
            // Skip a CSI sequence up to its final byte, or the one character of another escape
            if chars.next() == Some('[') {
                for char in chars.by_ref() {
                    if ('@'..='~').contains(&char) {
                        break;
                    }
                }
            }
        } else if !char.is_control() {
            stripped.push(char);
        }
    }
    stripped
}

// MARK: Timings
fn read_timings(path: &Path) -> BTreeMap<String, Duration> {
    fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| {
            let (name, seconds) = line.split_once('\t')?;
            Some((
                name.to_owned(),
                Duration::try_from_secs_f64(seconds.parse().ok()?).ok()?,
            ))
        })
        .collect()
}

fn write_timings(path: &Path, timings: &BTreeMap<String, Duration>) -> Result<()> {
    let contents = timings
        .iter()
        .map(|(name, duration)| format!("{name}\t{:.1}\n", duration.as_secs_f64()))
        .collect::<String>();
    fs::write(path, contents).with_context(|| format!("failed to write {}", path.display()))
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use std::env;

    use super::*;

    #[cfg(unix)]
    #[test]
    fn run_parallel_logs_each_job_and_reports_failures() -> Result<()> {
        let log_dir = env::temp_dir().join(format!("xtask-run-parallel-{}", std::process::id()));
        let mut echo = Command::new("echo");
        echo.arg("hello");
        let jobs = vec![
            Job::new("ok", [echo, Command::new("true")]),
            Job::new("fails", [Command::new("false"), Command::new("true")]),
        ];
        let error = run_parallel(jobs, &log_dir).err().context("a job failed")?;
        assert_eq!(error.to_string(), "jobs failed: fails");
        let ok = fs::read_to_string(log_dir.join("ok.log"))?;
        assert!(ok.contains("$ echo hello\nhello\n") && ok.contains("$ true\n"));
        let fails = fs::read_to_string(log_dir.join("fails.log"))?;
        assert!(fails.contains("$ false\n") && !fails.contains("$ true"));
        let timings = read_timings(&log_dir.join("timings.txt"));
        assert!(timings.contains_key("ok") && !timings.contains_key("fails"));
        fs::remove_dir_all(log_dir)?;
        Ok(())
    }

    #[test]
    fn progress_bars_fill_and_bounce() {
        assert_eq!(progress_bar(0.0), "[--------------------]");
        assert_eq!(progress_bar(0.5), "[=========>----------]");
        assert_eq!(progress_bar(1.0), "[====================]");
        assert_eq!(bouncing_bar(0), "[<=>-----------------]");
        assert_eq!(bouncing_bar(17), "[-----------------<=>]");
        assert_eq!(bouncing_bar(18), "[----------------<=>-]");
        assert_eq!(bouncing_bar(34), "[<=>-----------------]");
    }

    #[test]
    fn durations_switch_to_minutes() {
        assert_eq!(format_duration(Duration::from_millis(48_200)), "48.2s");
        assert_eq!(format_duration(Duration::from_secs(134)), "2m14s");
    }

    #[test]
    fn last_line_strips_colors_and_carriage_returns() -> Result<()> {
        let log = env::temp_dir().join(format!("xtask-last-line-{}.log", std::process::id()));
        fs::write(&log, "first\n\x1b[32mPASS\x1b[0m [ 1.0s] test\r\n\n")?;
        assert_eq!(last_line(&log), "PASS [ 1.0s] test");
        fs::remove_file(log)?;
        Ok(())
    }

    #[test]
    fn timings_round_trip() -> Result<()> {
        let path = env::temp_dir().join(format!("xtask-timings-{}.txt", std::process::id()));
        let timings = BTreeMap::from([("check-rust".to_owned(), Duration::from_secs(300))]);
        write_timings(&path, &timings)?;
        assert_eq!(read_timings(&path), timings);
        fs::remove_file(path)?;
        Ok(())
    }
}
