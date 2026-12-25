/*
 * Copyright (c) 2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#![allow(unused_variables)]

use std::collections::{HashMap, HashSet};
use std::io::{self, IsTerminal};
use std::path::Path;
use std::process::exit;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, SystemTime};
use std::{env, fs, thread};

use sha1::Sha1;
use threadpool::ThreadPool;

use crate::artifacts::{
    add_to_apk, create_bundle_module, create_classes_jar, create_zip, download_jar, extract_all,
    extract_jar, list_classes, remove_package_classes, valid_jar,
};
use crate::command::Cmd;
use crate::log::{Log, LogEntry};
use crate::tasks::android::manifest_merge::merge_manifests;
use crate::tasks::cargo::CrateBuild;

// MARK: Task
#[derive(Debug, Clone)]
pub(crate) struct Task {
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
    /// Adds the files of archives and uncompressed files with their names to an APK
    AddToApk {
        source: String,
        archives: Vec<String>,
        files: Vec<(String, String)>,
        destination: String,
    },
    /// Creates the base module of an App Bundle from the files of APKs and files with their names
    /// in an APK
    BundleModule {
        archives: Vec<String>,
        files: Vec<(String, String)>,
        destination: String,
    },
    /// Files and directories with their names in the ZIP archive, and the archive
    Zip(Vec<(String, String)>, String),
    /// Replaces a directory with the contents of a ZIP archive
    Unzip(String, String),
    Command(Cmd),
    Crate(CrateBuild),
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
        // Cargo knows itself what changed
        if matches!(self.action, TaskAction::Crate(_)) {
            return true;
        }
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

        // A task that fails halfway can leave outputs behind, so it's unfinished until it's done
        log.lock().expect("Could not lock mutex").add(LogEntry {
            path: state.path.clone(),
            mtime: Duration::ZERO,
            hash: None,
        });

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
            TaskAction::AddToApk {
                source,
                archives,
                files,
                destination,
            } => {
                let names = archives
                    .iter()
                    .chain(files.iter().map(|(file, _)| file))
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(" ");
                add_to_apk(source, archives, files, destination).unwrap_or_else(|error| {
                    eprintln!("Failed to add {names} to {source}: {error}");
                    exit(1);
                });
                format!("add {names} to {destination}")
            }
            TaskAction::BundleModule {
                archives,
                files,
                destination,
            } => {
                create_bundle_module(archives, files, destination).unwrap_or_else(|error| {
                    eprintln!("Failed to create {destination}: {error}");
                    exit(1);
                });
                format!("bundle module {destination}")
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
                command.run();
                command.to_string()
            }
            TaskAction::Crate(build) => build.execute(),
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
    tasks: Vec<Task>,
}

impl ExecutorBuilder {
    pub(crate) const fn new() -> Self {
        Self { tasks: Vec::new() }
    }

    pub(crate) fn add_task(
        &mut self,
        action: TaskAction,
        inputs: Vec<String>,
        outputs: Vec<String>,
    ) {
        if !self.tasks.iter().any(|task| task.outputs == outputs) {
            self.tasks.push(Task {
                action,
                inputs,
                outputs,
            });
        }
    }

    pub(crate) fn add_task_phony(&mut self, inputs: Vec<String>, outputs: Vec<String>) {
        self.add_task(TaskAction::Phony(outputs.join(" ")), inputs, outputs);
    }

    pub(crate) fn add_task_cmd(&mut self, command: Cmd, inputs: Vec<String>, outputs: Vec<String>) {
        self.add_task(TaskAction::Command(command), inputs, outputs);
    }

    #[cfg(test)]
    pub(crate) fn add_task_cp(&mut self, src: String, dst: String) {
        self.add_task(
            TaskAction::Copy(src.clone(), dst.clone()),
            vec![src],
            vec![dst],
        );
    }

    pub(crate) fn build(self, log_path: &str) -> Executor {
        Executor::new(&self.tasks, log_path)
    }
}

// MARK: Planner
/// Finds the tasks that need to run, in the order of their dependencies
struct Planner<'a> {
    tasks: &'a [Task],
    /// The index of the task that makes an output
    producers: HashMap<&'a str, usize>,
    log: &'a Log,
    /// The tasks that are being visited, to detect cycles
    path: Vec<usize>,
    /// Whether a visited task needs to run
    visited: HashMap<usize, bool>,
    planned: Vec<PlannedTask>,
}

impl<'a> Planner<'a> {
    fn plan(tasks: &'a [Task], log: &'a Log) -> Vec<PlannedTask> {
        let mut planner = Self {
            tasks,
            producers: tasks
                .iter()
                .enumerate()
                .flat_map(|(index, task)| {
                    task.outputs
                        .iter()
                        .map(move |output| (output.as_str(), index))
                })
                .collect(),
            log,
            path: Vec::new(),
            visited: HashMap::new(),
            planned: Vec::new(),
        };
        for index in 0..tasks.len() {
            planner.visit(index);
        }
        planner.planned
    }

    // Returns whether the task needs to run, a task that runs changes all tasks that depend on it
    fn visit(&mut self, index: usize) -> bool {
        if let Some(needs_run) = self.visited.get(&index) {
            return *needs_run;
        }
        if let Some(start) = self.path.iter().position(|other| *other == index) {
            eprintln!("Circular dependency in tasks detected:");
            for index in &self.path[start..] {
                eprintln!("  {}", self.tasks[*index].outputs.join(" "));
            }
            exit(1);
        }

        self.path.push(index);
        let task = &self.tasks[index];
        let mut dependencies = task
            .inputs
            .iter()
            .filter_map(|input| self.producers.get(input.as_str()).copied())
            .collect::<Vec<_>>();
        dependencies.sort_unstable();
        dependencies.dedup();
        dependencies.retain(|dependency| self.visit(*dependency));
        self.path.pop();

        let needs_run = !dependencies.is_empty() || task.needs_run(self.log);
        if needs_run {
            self.planned.push(PlannedTask {
                index,
                task: task.clone(),
                dependencies,
            });
        }
        self.visited.insert(index, needs_run);
        needs_run
    }
}

#[derive(Clone)]
struct PlannedTask {
    index: usize,
    task: Task,
    /// The indexes of the tasks that run before this one
    dependencies: Vec<usize>,
}

// MARK: Executor
pub(crate) struct Executor {
    log: Arc<Mutex<Log>>,
    tasks: Vec<PlannedTask>,
}

impl Executor {
    fn new(tasks: &[Task], log_path: &str) -> Self {
        let log = Log::new(log_path);
        Self {
            tasks: Planner::plan(tasks, &log),
            log: Arc::new(Mutex::new(log)),
        }
    }

    pub(crate) const fn total_tasks(&self) -> usize {
        self.tasks.len()
    }

    pub(crate) fn execute(&self, verbose: bool, thread_count: Option<usize>) {
        if self.tasks.is_empty() {
            return;
        }
        if verbose {
            for task in &self.tasks {
                println!("{:#?}", task.task);
            }
        }

        let pretty_print = !verbose
            && io::stdout().is_terminal()
            && env::var_os("NO_COLOR").is_none()
            && env::var_os("CI").is_none();
        if pretty_print {
            println!();
        }

        // The tasks start in the order of their dependencies, so a thread that waits for one never
        // blocks it
        let pool = ThreadPool::new_fixed(
            thread_count.unwrap_or_else(|| thread::available_parallelism().map_or(1, |n| n.get())),
        );
        let done = Arc::new((Mutex::new(HashSet::new()), Condvar::new()));
        let task_counter = Arc::new(AtomicUsize::new(1));
        let total_tasks = self.tasks.len();
        for planned in self.tasks.iter().cloned() {
            let log = self.log.clone();
            let done = done.clone();
            let task_counter = task_counter.clone();
            pool.execute(move || {
                let (done_tasks, changed) = &*done;
                drop(
                    changed
                        .wait_while(
                            done_tasks.lock().expect("Could not lock mutex"),
                            |done_tasks| {
                                !planned
                                    .dependencies
                                    .iter()
                                    .all(|dependency| done_tasks.contains(dependency))
                            },
                        )
                        .expect("Could not lock mutex"),
                );

                planned
                    .task
                    .execute(log, task_counter, total_tasks, pretty_print);

                done_tasks
                    .lock()
                    .expect("Could not lock mutex")
                    .insert(planned.index);
                changed.notify_all();
            });
        }
        pool.join();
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
            let executor = executor.build(&path("bob.log"));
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
    fn visits_shared_dependencies_once() {
        // Without remembering visited tasks this takes 2^64 visits
        let temp = tempfile::tempdir().expect("create test directory");
        let path = |name: &str| temp.path().join(name).to_string_lossy().into_owned();
        fs::write(path("0"), b"").expect("write input");
        let mut executor = ExecutorBuilder::new();
        for layer in 0..64 {
            for side in ["a", "b"] {
                let inputs = if layer == 0 {
                    vec![path("0")]
                } else {
                    vec![path(&format!("a{layer}")), path(&format!("b{layer}"))]
                };
                executor.add_task(
                    TaskAction::Copy(path("0"), path(&format!("{side}{}", layer + 1))),
                    inputs,
                    vec![path(&format!("{side}{}", layer + 1))],
                );
            }
        }
        let executor = executor.build(&path("bob.log"));
        assert_eq!(executor.total_tasks(), 128);
        executor.execute(false, Some(2));
        assert!(Path::new(&path("b64")).exists());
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
            let executor = executor.build(&path("bob.log"));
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
