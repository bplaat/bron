/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Dependencies in Git repositories, which are checked out in the global cache and then used like
//! any other project. The revision is fixed, so a checkout never changes.

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Deserialize;

use crate::utils::{cache_dir, short_hash};

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct GitDependency {
    pub git: String,
    pub rev: Option<String>,
    pub tag: Option<String>,
    /// The directory of the project in the repository
    pub path: Option<String>,
}

impl GitDependency {
    /// Checks out the repository when it isn't in the cache, and returns the path of the project
    pub(crate) fn checkout(&self) -> Result<PathBuf, String> {
        self.checkout_in(&cache_dir().join("git"))
    }

    fn checkout_in(&self, cache: &Path) -> Result<PathBuf, String> {
        let (revision, reference) = match (&self.rev, &self.tag) {
            (Some(rev), None) => (rev, rev.clone()),
            (None, Some(tag)) => (tag, format!("refs/tags/{tag}")),
            _ => return Err(format!("{} needs a rev or a tag", self.git)),
        };
        if revision.starts_with('-') {
            return Err(format!("Invalid revision {revision} of {}", self.git));
        }
        let url = self.git.trim_end_matches('/');
        let name = url.rsplit(['/', ':']).next().unwrap_or(url);
        let hash = short_hash(format!("{url} {reference}").as_bytes());
        let name = format!("{}-{hash}", name.trim_end_matches(".git"));
        let dir = cache.join(&name);
        if !dir.exists() {
            println!("Downloading {url} {revision}");
            // A checkout that failed halfway must not be used the next time
            let partial = cache.join(format!("{name}.partial"));
            if partial.exists() {
                fs::remove_dir_all(&partial)
                    .map_err(|error| format!("Can't remove {}: {error}", partial.display()))?;
            }
            // Only the files of the revision are downloaded
            let options = ["clone", "--quiet", "--filter=blob:none", "--no-checkout"];
            git(options.map(OsStr::new).into_iter().chain([
                "--".as_ref(),
                url.as_ref(),
                partial.as_os_str(),
            ]))?;
            let in_checkout = |args: &[&str]| {
                let dir = [OsStr::new("-C"), partial.as_os_str()];
                git(dir.into_iter().chain(args.iter().map(OsStr::new)))
            };
            in_checkout(&["checkout", "--quiet", "--detach", &reference])?;
            in_checkout(&["submodule", "--quiet", "update", "--init", "--recursive"])?;
            fs::rename(&partial, &dir)
                .map_err(|error| format!("Can't create {}: {error}", dir.display()))?;
        }
        Ok(match &self.path {
            Some(path) => dir.join(path),
            None => dir,
        })
    }
}

fn git<'a>(args: impl Iterator<Item = &'a OsStr>) -> Result<(), String> {
    let mut command = Command::new("git");
    command.args(args);
    match command.status() {
        Ok(status) if status.success() => Ok(()),
        Ok(_) => Err(format!("Command failed: {command:?}")),
        Err(error) => Err(format!("Can't run git: {error}")),
    }
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_out_a_fixed_revision_once() {
        let directory = tempfile::tempdir().unwrap();
        let repository = directory.path().join("mul.git");
        let cache = directory.path().join("cache");
        let run = |args: &[&str]| {
            let output = Command::new("git")
                .arg("-C")
                .arg(&repository)
                .args(["-c", "user.name=Bob", "-c", "user.email=bob@example.com"])
                .args(["-c", "commit.gpgsign=false", "-c", "tag.gpgsign=false"])
                .args(args)
                .output()
                .unwrap();
            assert!(output.status.success(), "git {args:?}");
            String::from_utf8(output.stdout).unwrap().trim().to_string()
        };
        let commit = |contents: &str| {
            fs::write(repository.join("lib/bob.toml"), contents).unwrap();
            run(&["add", "."]);
            run(&["commit", "--quiet", "-m", contents]);
        };
        fs::create_dir_all(repository.join("lib")).unwrap();
        run(&["init", "--quiet"]);
        commit("first");
        run(&["tag", "v1"]);
        let first = run(&["rev-parse", "HEAD"]);
        commit("second");

        let dependency = |rev: Option<&str>, tag: Option<&str>| GitDependency {
            git: repository.display().to_string(),
            rev: rev.map(str::to_string),
            tag: tag.map(str::to_string),
            path: Some("lib".to_string()),
        };
        let read = |dependency: GitDependency| {
            let path = dependency.checkout_in(&cache)?;
            Ok::<_, String>(fs::read_to_string(path.join("bob.toml")).unwrap())
        };
        assert!(dependency(None, None).checkout_in(&cache).is_err());
        assert!(
            dependency(Some("a"), Some("b"))
                .checkout_in(&cache)
                .is_err()
        );
        // A failed checkout is tried again
        assert!(read(dependency(None, Some("v2"))).is_err());
        run(&["tag", "v2"]);
        assert_eq!(read(dependency(None, Some("v2"))).unwrap(), "second");
        assert_eq!(read(dependency(Some(&first), None)).unwrap(), "first");
        assert_eq!(read(dependency(None, Some("v1"))).unwrap(), "first");

        // The cache works without the repository
        fs::remove_dir_all(&repository).unwrap();
        assert_eq!(read(dependency(None, Some("v1"))).unwrap(), "first");
    }
}
