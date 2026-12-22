/*
 * Copyright (c) 2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![allow(unused_variables)]

use std::collections::HashSet;
use std::io::{self, IsTerminal};
use std::path::Path;
use std::process::{Command, exit};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};
use std::{env, fs, thread};

use sha1::Sha1;
use threadpool::ThreadPool;

use crate::artifacts::{
    add_to_apk, create_classes_jar, create_zip, download_jar, extract_all, extract_jar,
    list_classes, remove_package_classes, valid_jar,
};
use crate::log::{Log, LogEntry};
use crate::tasks::android::manifest_merge::merge_manifests;

// MARK: Task
#[derive(Debug, Clone)]
pub(crate) struct Task {
    id: usize,
    action: TaskAction,
    inputs: Vec<String>,
    outputs: Vec<String>,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub(crate) enum TaskAction {
    Phony(String),
    Copy(String, String),
    Download(String, String, String),
    ExtractJar(String, String, String),
    MergeManifest {
        app: String,
        libraries: Vec<String>,
        application_id: String,
        output: String,
    },
    /// The class files in a package directory
    RemoveClasses(String),
    /// The classes directory with its packages, and the JAR
    ClassesJar(String, Vec<String>, String),
    ListClasses {
        packages: Vec<String>,
        jars: Vec<String>,
        list: String,
        services: String,
    },
    /// An APK, the archives with the files to add, and the new APK
    AddToApk(String, Vec<String>, String),
    /// Files and directories with their names in the ZIP archive, and the archive
    Zip(Vec<(String, String)>, String),
    /// Replaces a directory with the contents of a ZIP archive
    Unzip(String, String),
    Command(String),
    Multiple(Vec<TaskAction>),
}

impl Task {
    /// The log entry with the action and the state of the inputs, which each task has for itself
    /// because tasks can share inputs. Returns `None` when an input doesn't exist.
    fn state(&self, log: &Log) -> Option<LogEntry> {
        let mut inputs = self.inputs.iter().collect::<Vec<_>>();
        inputs.sort();
        let mut state = format!("{:?}", self.action);
        for input in inputs {
            let metadata = fs::metadata(input).ok()?;
            if metadata.is_dir() {
                // The last time that a task made the directory
                let mtime = log.get(input).map_or_else(
                    || {
                        metadata
                            .modified()
                            .expect("Failed to get modified time")
                            .duration_since(SystemTime::UNIX_EPOCH)
                            .expect("Time went backwards")
                    },
                    |entry| entry.mtime,
                );
                state.push_str(&format!("\n{input} {mtime:?}"));
            } else {
                let hash = Sha1::digest(fs::read(input).unwrap_or_else(|_| {
                    eprintln!("Can't read input file: {input}");
                    exit(1)
                }));
                state.push_str(&format!("\n{input} {hash:?}"));
            }
        }
        Some(LogEntry {
            path: format!("task:{}", self.outputs.join(",")),
            mtime: Duration::ZERO,
            hash: Some(Sha1::digest(state)),
        })
    }

    fn needs_run(&self, log: &Log) -> bool {
        if let TaskAction::Download(_, destination, _) = &self.action
            && !valid_jar(destination)
        {
            return true;
        }
        self.outputs
            .iter()
            .any(|output| !Path::new(output).exists())
            || self.state(log).is_none_or(|state| {
                log.get(&state.path)
                    .is_none_or(|entry| entry.hash != state.hash)
            })
    }

    fn execute(
        &self,
        log: Arc<Mutex<Log>>,
        task_counter: Arc<AtomicUsize>,
        total_tasks: usize,
        pretty_print: bool,
    ) {
        // Get the state before running, so inputs that change meanwhile run the task again
        let state = self
            .state(&log.lock().expect("Could not lock mutex"))
            .unwrap_or_else(|| {
                eprintln!("Can't open the input files of: {}", self.outputs.join(" "));
                exit(1)
            });

        // Create output directories
        for output in &self.outputs {
            if let Some(parent) = Path::new(output).parent() {
                fs::create_dir_all(parent).unwrap_or_else(|e| {
                    eprintln!("Can't create output directory: {} {}", parent.display(), e);
                    exit(1)
                });
            }
        }

        // Execute command
        let line = self.action.execute();
        let current_task = task_counter.fetch_add(1, Ordering::SeqCst);
        let line = format!("[{current_task}/{total_tasks}] {line}");
        if pretty_print {
            let term_width = terminal_size::terminal_size()
                .map(|(w, _)| w.0 as usize)
                .unwrap_or(80);
            println!(
                "\x1B[1A\x1B[2K{}",
                if line.len() > term_width {
                    format!("{}...", &line[..term_width - 3])
                } else {
                    line.to_string()
                }
            );
        } else {
            println!("{line}");
        }

        // Update log entries of the task and its output dirs
        {
            let mut log = log.lock().expect("Could not lock mutex");
            log.add(state);
            for output in &self.outputs {
                let metadata = fs::metadata(output).unwrap_or_else(|_| {
                    eprintln!("Can't open output file: {output}");
                    exit(1)
                });
                if metadata.is_dir() {
                    log.add(LogEntry {
                        path: output.clone(),
                        mtime: SystemTime::now()
                            .duration_since(SystemTime::UNIX_EPOCH)
                            .expect("Time went backwards"),
                        hash: None,
                    });
                }
            }
        }
    }
}

impl TaskAction {
    fn execute(&self) -> String {
        match self {
            TaskAction::Phony(dest) => dest.clone(),
            TaskAction::Copy(src, dst) => {
                #[cfg(target_os = "macos")]
                if let Err(error) = fs::remove_file(dst)
                    && error.kind() != io::ErrorKind::NotFound
                {
                    eprintln!("Failed to replace {dst}: {error}");
                    exit(1);
                }
                fs::copy(src, dst).unwrap_or_else(|_| {
                    eprintln!("Failed to copy {src} to {dst}");
                    exit(1)
                });
                format!("cp {src} {dst}")
            }
            TaskAction::Download(url, destination, lock_file) => {
                download_jar(url, destination, lock_file).unwrap_or_else(|error| {
                    eprintln!("Failed to download {url}: {error}");
                    exit(1);
                });
                format!("download {url} to {destination}")
            }
            TaskAction::ExtractJar(source, destination, rules) => {
                extract_jar(source, destination, rules).unwrap_or_else(|error| {
                    eprintln!("Failed to extract {source}: {error}");
                    exit(1);
                });
                format!("extract classes from {source} to {destination}")
            }
            TaskAction::MergeManifest {
                app,
                libraries,
                application_id,
                output,
            } => {
                let read = |path: &String| {
                    fs::read_to_string(path).unwrap_or_else(|error| {
                        eprintln!("Can't read {path}: {error}");
                        exit(1);
                    })
                };
                let libraries = libraries.iter().map(read).collect::<Vec<_>>();
                let merged = merge_manifests(&read(app), &libraries, application_id);
                fs::write(output, merged).unwrap_or_else(|error| {
                    eprintln!("Can't write {output}: {error}");
                    exit(1);
                });
                format!("merge manifests into {output}")
            }
            TaskAction::RemoveClasses(dir) => {
                remove_package_classes(dir).unwrap_or_else(|error| {
                    eprintln!("Failed to remove the classes in {dir}: {error}");
                    exit(1);
                });
                format!("rm {dir}/*.class")
            }
            TaskAction::ClassesJar(classes_dir, packages, destination) => {
                create_classes_jar(classes_dir, packages, destination).unwrap_or_else(|error| {
                    eprintln!("Failed to create {destination}: {error}");
                    exit(1);
                });
                format!("jar {destination}")
            }
            TaskAction::ListClasses {
                packages,
                jars,
                list,
                services,
            } => {
                list_classes(packages, jars, list, services).unwrap_or_else(|error| {
                    eprintln!("Failed to create {list}: {error}");
                    exit(1);
                });
                format!("list classes in {list}")
            }
            TaskAction::AddToApk(source, archives, destination) => {
                let names = archives.join(" ");
                add_to_apk(source, archives, destination).unwrap_or_else(|error| {
                    eprintln!("Failed to add {names} to {source}: {error}");
                    exit(1);
                });
                format!("add {names} to {destination}")
            }
            TaskAction::Zip(entries, destination) => {
                create_zip(entries, destination).unwrap_or_else(|error| {
                    eprintln!("Failed to create {destination}: {error}");
                    exit(1);
                });
                format!("zip {destination}")
            }
            TaskAction::Unzip(source, destination) => {
                fs::remove_dir_all(destination)
                    .and_then(|()| extract_all(source, destination))
                    .unwrap_or_else(|error| {
                        eprintln!("Failed to extract {source}: {error}");
                        exit(1);
                    });
                format!("unzip {source} to {destination}")
            }
            TaskAction::Command(command) => {
                let status = if cfg!(windows) {
                    let parts = command.split(' ').collect::<Vec<_>>();
                    Command::new(parts[0]).args(&parts[1..]).status()
                } else {
                    Command::new("sh").arg("-c").arg(command).status()
                }
                .unwrap_or_else(|_| {
                    eprintln!("Failed to execute command: {command}");
                    exit(1)
                });
                if !status.success() {
                    eprintln!("Command failed: {command}");
                    exit(1);
                }
                command.clone()
            }
            TaskAction::Multiple(actions) => {
                let mut lines = Vec::new();
                for action in actions {
                    lines.push(action.execute());
                }
                lines.join(" && ")
            }
        }
    }
}

// MARK: ExecutorBuilder
pub(crate) struct ExecutorBuilder {
    tasks_id_counter: usize,
    tasks: Vec<Task>,
}

impl ExecutorBuilder {
    pub(crate) const fn new() -> Self {
        Self {
            tasks_id_counter: 0,
            tasks: Vec::new(),
        }
    }

    pub(crate) fn add_task(
        &mut self,
        action: TaskAction,
        inputs: Vec<String>,
        outputs: Vec<String>,
    ) {
        if !self.tasks.iter().any(|task| task.outputs == outputs) {
            self.tasks.push(Task {
                id: self.tasks_id_counter,
                action,
                inputs,
                outputs,
            });
            self.tasks_id_counter += 1;
        }
    }

    pub(crate) fn add_task_phony(&mut self, inputs: Vec<String>, outputs: Vec<String>) {
        self.add_task(TaskAction::Phony(outputs.join(" ")), inputs, outputs);
    }

    pub(crate) fn add_task_cmd(
        &mut self,
        command: String,
        inputs: Vec<String>,
        outputs: Vec<String>,
    ) {
        self.add_task(TaskAction::Command(command), inputs, outputs);
    }

    #[cfg(any(target_os = "macos", test))]
    pub(crate) fn add_task_cp(&mut self, src: String, dst: String) {
        self.add_task(
            TaskAction::Copy(src.clone(), dst.clone()),
            vec![src],
            vec![dst],
        );
    }

    pub(crate) fn build(self, log_path: &str) -> Executor {
        Executor::new(self.tasks, log_path)
    }
}

// MARK: Circular Dependency Detection
fn detect_circular_dependencies(tasks: &[Task]) {
    for task in tasks {
        let mut visited = HashSet::new();
        let mut rec_stack = HashSet::new();
        if has_cycle(task, tasks, &mut visited, &mut rec_stack) {
            // Build the cycle path for error reporting
            let mut cycle_path = Vec::new();
            let mut current_stack = HashSet::new();
            find_cycle_path(task, tasks, &mut current_stack, &mut cycle_path);

            eprintln!("Circular dependency in tasks detected!\n");
            eprintln!("Problematic tasks:");
            for task_id in &cycle_path {
                for t in tasks {
                    if t.id == *task_id {
                        eprintln!(
                            "  Task {}: inputs={:?}, outputs={:?}",
                            t.id, t.inputs, t.outputs
                        );
                    }
                }
            }
            eprintln!("\nDependency cycle:");
            for (i, task_id) in cycle_path.iter().enumerate() {
                for t in tasks {
                    if t.id == *task_id {
                        eprint!("  Task {} (outputs: {:?})", t.id, t.outputs);
                        if i < cycle_path.len() - 1 {
                            eprintln!(" →");
                        } else {
                            eprintln!(" → [CYCLE]");
                        }
                    }
                }
            }
            exit(1);
        }
    }
}

fn has_cycle(
    task: &Task,
    all_tasks: &[Task],
    visited: &mut HashSet<usize>,
    rec_stack: &mut HashSet<usize>,
) -> bool {
    visited.insert(task.id);
    rec_stack.insert(task.id);

    for input in &task.inputs {
        for other_task in all_tasks {
            if other_task.outputs.contains(input) {
                if !visited.contains(&other_task.id) {
                    if has_cycle(other_task, all_tasks, visited, rec_stack) {
                        return true;
                    }
                } else if rec_stack.contains(&other_task.id) {
                    return true;
                }
            }
        }
    }

    rec_stack.remove(&task.id);
    false
}

fn find_cycle_path(
    task: &Task,
    all_tasks: &[Task],
    current_stack: &mut HashSet<usize>,
    cycle_path: &mut Vec<usize>,
) -> bool {
    current_stack.insert(task.id);
    cycle_path.push(task.id);

    for input in &task.inputs {
        for other_task in all_tasks {
            if other_task.outputs.contains(input) {
                if current_stack.contains(&other_task.id) {
                    // Found the cycle, keep only the cycle part
                    while let Some(&id) = cycle_path.first() {
                        if id == other_task.id {
                            break;
                        }
                        cycle_path.remove(0);
                    }
                    cycle_path.push(other_task.id);
                    return true;
                }
                if find_cycle_path(other_task, all_tasks, current_stack, cycle_path) {
                    return true;
                }
            }
        }
    }

    cycle_path.pop();
    current_stack.remove(&task.id);
    false
}

// MARK: Executor
pub(crate) struct Executor {
    log: Arc<Mutex<Log>>,
    tasks: Vec<Task>,
}

impl Executor {
    fn new(tasks: Vec<Task>, log_path: &str) -> Self {
        // Detect circular dependencies before processing
        detect_circular_dependencies(&tasks);

        fn visit_task(
            task: &Task,
            all_tasks: &[Task],
            new_tasks: &mut Vec<Task>,
            log: &Log,
        ) -> bool {
            // A task that is already planned changes all tasks that depend on it
            if new_tasks.iter().any(|t| t.id == task.id) {
                return true;
            }

            let mut inputs_changed = task.needs_run(log);
            for input in &task.inputs {
                for other_task in all_tasks {
                    if other_task.outputs.contains(input) {
                        inputs_changed |= visit_task(other_task, all_tasks, new_tasks, log);
                    }
                }
            }

            if inputs_changed {
                new_tasks.push(task.clone());
            }
            inputs_changed
        }

        // Create new task tree with all needed tasks
        let log = Log::new(log_path);
        let mut new_tasks = Vec::new();
        let last_task = tasks.last().expect("No tasks to execute");
        visit_task(last_task, &tasks, &mut new_tasks, &log);

        Self {
            log: Arc::new(Mutex::new(log)),
            tasks: new_tasks,
        }
    }

    pub(crate) const fn total_tasks(&self) -> usize {
        self.tasks.len()
    }

    pub(crate) fn execute(&mut self, verbose: bool, thread_count: Option<usize>) {
        // Start execution if there is a last task
        if let Some(last_task) = self.tasks.last() {
            // Print task tree
            if verbose {
                println!("{:#?}", self.tasks);
            }

            let pretty_print = !verbose
                && io::stdout().is_terminal()
                && env::var_os("NO_COLOR").is_none()
                && env::var_os("CI").is_none();
            if pretty_print {
                println!();
            }

            let pool = ThreadPool::new_fixed(
                thread_count
                    .unwrap_or_else(|| thread::available_parallelism().map_or(1, |n| n.get())),
            );
            self.execute_task(
                last_task,
                &pool,
                Arc::new(Mutex::new(Vec::new())),
                Arc::new(Mutex::new(Vec::new())),
                Arc::new(AtomicUsize::new(1)),
                pretty_print,
            );
            pool.join();
        }
    }

    fn execute_task(
        &self,
        task: &Task,
        pool: &ThreadPool,
        scheduled_task_ids: Arc<Mutex<Vec<usize>>>,
        done_task_ids: Arc<Mutex<Vec<usize>>>,
        task_counter: Arc<AtomicUsize>,
        pretty_print: bool,
    ) {
        // Check if task is already scheduled
        {
            let mut scheduled_task_ids = scheduled_task_ids.lock().expect("Could not lock mutex");
            if scheduled_task_ids.contains(&task.id) {
                return;
            }
            scheduled_task_ids.push(task.id);
        }

        // Find and run dependencies
        let mut dependency_ids = Vec::new();
        for input in &task.inputs {
            for other_task in &self.tasks {
                if other_task.outputs.contains(input) {
                    dependency_ids.push(other_task.id);
                    self.execute_task(
                        other_task,
                        pool,
                        scheduled_task_ids.clone(),
                        done_task_ids.clone(),
                        task_counter.clone(),
                        pretty_print,
                    );
                }
            }
        }

        let task = task.clone();
        let log = self.log.clone();
        let task_counter: Arc<AtomicUsize> = task_counter.clone();
        let total_tasks = self.tasks.len();
        pool.execute(move || {
            // Wait for dependencies to finish
            if !dependency_ids.is_empty() {
                while {
                    let done_task_ids = done_task_ids.lock().expect("Could not lock mutex");
                    !dependency_ids
                        .iter()
                        .all(|dep_id| done_task_ids.contains(dep_id))
                } {
                    thread::yield_now();
                }
            }

            // Execute task
            task.execute(log, task_counter, total_tasks, pretty_print);

            // Mark task as done
            {
                let mut done_ids = done_task_ids.lock().expect("Could not lock mutex");
                done_ids.push(task.id);
            }
        });
    }
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(target_os = "macos")]
    fn copying_a_rebuilt_executable_replaces_its_inode() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};

        let temp = tempfile::tempdir().unwrap();
        let directory = temp.path();
        let source = directory.join("source");
        let destination = directory.join("destination");
        let previous = directory.join("previous");
        fs::write(&source, b"first build").unwrap();
        fs::set_permissions(&source, fs::Permissions::from_mode(0o755)).unwrap();
        let action = TaskAction::Copy(
            source.to_string_lossy().into_owned(),
            destination.to_string_lossy().into_owned(),
        );
        action.execute();
        fs::hard_link(&destination, &previous).unwrap();
        fs::write(&source, b"second build").unwrap();
        action.execute();

        let metadata = fs::metadata(&destination).unwrap();
        assert_ne!(metadata.ino(), fs::metadata(&previous).unwrap().ino());
        assert_eq!(metadata.permissions().mode() & 0o777, 0o755);
        assert_eq!(fs::read(&destination).unwrap(), b"second build");
        assert_eq!(fs::read(&previous).unwrap(), b"first build");
    }

    #[test]
    fn download_reuses_existing_file_while_holding_lock() {
        let temp = tempfile::tempdir().expect("create test directory");
        let directory = temp.path();
        let destination = directory.join("dependency.jar");
        let lock_file = directory.join("download.lock");
        let mut jar = b"PK\x05\x06".to_vec();
        jar.extend_from_slice(&[0; 18]);
        fs::write(&destination, &jar).expect("write existing download");

        let action = TaskAction::Download(
            "invalid://unused".to_owned(),
            destination.to_string_lossy().into_owned(),
            lock_file.to_string_lossy().into_owned(),
        );
        action.execute();

        assert_eq!(fs::read(destination).expect("read existing download"), jar);
        assert!(lock_file.exists());
    }

    #[test]
    fn runs_every_task_with_a_changed_input_in_separate_builds() {
        let temp = tempfile::tempdir().expect("create test directory");
        let path = |name: &str| temp.path().join(name).to_string_lossy().into_owned();
        let planned_tasks = |output: &str| {
            let mut executor = ExecutorBuilder::new();
            executor.add_task_cp(path("input"), path(output));
            let mut executor = executor.build(&path("bob.log"));
            let planned_tasks = executor.total_tasks();
            executor.execute(false, Some(1));
            planned_tasks
        };

        fs::write(path("input"), b"old").expect("write input");
        assert_eq!((planned_tasks("debug"), planned_tasks("release")), (1, 1));
        assert_eq!((planned_tasks("debug"), planned_tasks("release")), (0, 0));
        fs::write(path("input"), b"new").expect("write input");
        assert_eq!((planned_tasks("debug"), planned_tasks("release")), (1, 1));
        assert_eq!(fs::read(path("release")).expect("read output"), b"new");
    }

    #[test]
    fn runs_again_when_the_action_or_the_list_of_inputs_changes() {
        let temp = tempfile::tempdir().expect("create test directory");
        let path = |name: &str| temp.path().join(name).to_string_lossy().into_owned();
        fs::write(path("a"), b"a").expect("write input");
        fs::write(path("b"), b"b").expect("write input");
        let planned_tasks = |source: &str, inputs: &[&str]| {
            let mut executor = ExecutorBuilder::new();
            executor.add_task(
                TaskAction::Copy(path(source), path("output")),
                inputs.iter().map(|input| path(input)).collect(),
                vec![path("output")],
            );
            let mut executor = executor.build(&path("bob.log"));
            let planned_tasks = executor.total_tasks();
            executor.execute(false, Some(1));
            planned_tasks
        };

        assert_eq!(planned_tasks("a", &["a", "b"]), 1);
        assert_eq!(planned_tasks("a", &["b", "a"]), 0);
        assert_eq!(planned_tasks("a", &["a"]), 1);
        assert_eq!(planned_tasks("b", &["b"]), 1);
        assert_eq!(planned_tasks("b", &["b"]), 0);
        assert_eq!(fs::read(path("output")).expect("read output"), b"b");
    }
}
