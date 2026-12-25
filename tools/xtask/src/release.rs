/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::fs;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, bail};
use regex::Regex;

use crate::Xtask;
use crate::build::{bob_release, bob_release_apk, manifest_package};
use crate::process::{capture, run};

impl Xtask {
    /// Builds a bob app signed with its own key and publishes it as a GitHub release
    pub(crate) fn release_android(&self, selected: Option<&str>) -> Result<()> {
        let selected = selected.context("release-android needs the name of an app")?;
        let app = self.root.join("apps/android").join(selected);
        let (name, version) = manifest_package(&app.join("bob.toml"))?;
        // Without it bob signs with the debug key
        if !app.join("keystore.jks").is_file() {
            bail!("{selected} has no keystore.jks to sign the release with");
        }
        let commit = release_commit()?;
        let title = app_title(&fs::read_to_string(app.join("res/values/strings.xml"))?)?;
        let (tag, title) = self.android_tag_and_title(&name, &title, &version);
        let notes = release_notes(&fs::read_to_string(app.join("CHANGELOG.md"))?, &version)?;

        // The App Bundle is for Google Play
        bob_release(&self.build_bob()?, &app, &["--aab"])?;
        run(Command::new("gh")
            .args(["release", "create", &tag])
            .args(["--target", &commit])
            .args(["--title", &title])
            .args([
                "--notes",
                &format!(
                    "{notes}\n\nDownload the `.apk` file and open it to install the application"
                ),
            ])
            .arg(bob_release_apk(&app)?))
    }

    // A web app with a Docker image of the same name already uses the clean name
    fn android_tag_and_title(&self, name: &str, title: &str, version: &str) -> (String, String) {
        let dockerfile = self.root.join("apps/web").join(name).join("Dockerfile");
        let (tag_suffix, title_suffix) = if dockerfile.is_file() {
            ("-android", " Android")
        } else {
            ("", "")
        };
        (
            format!("{name}{tag_suffix}/v{version}"),
            format!("{title}{title_suffix} v{version}"),
        )
    }

    /// Prints the changelog section of the current version of an app, for its release notes
    pub(crate) fn print_release_notes(&self, app: Option<&str>) -> Result<()> {
        let app = self
            .root
            .join(app.context("release-notes needs the folder of an app")?);
        println!("{}", app_release_notes(&app)?);
        Ok(())
    }

    /// Prints the release notes of an app's current version for Google Play
    pub(crate) fn print_play_release_notes(&self, app: Option<&str>) -> Result<()> {
        let app = self
            .root
            .join(app.context("play-release-notes needs the folder of an app")?);
        println!("{}", play_release_notes(&app_release_notes(&app)?));
        Ok(())
    }
}

/// Google Play shows at most this many characters of release notes
const PLAY_RELEASE_NOTES_LIMIT: usize = 500;

/// The lines of release notes without their headings, as many whole lines as Google Play shows
fn play_release_notes(notes: &str) -> String {
    let mut text = String::new();
    let lines = notes
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'));
    for line in lines.map(plain_text) {
        let separator = usize::from(!text.is_empty());
        if text.chars().count() + separator + line.chars().count() > PLAY_RELEASE_NOTES_LIMIT {
            break;
        }
        if separator == 1 {
            text.push('\n');
        }
        text.push_str(&line);
    }
    text
}

// Play shows release notes as plain text, so drop the Markdown of emphasis, code and link targets
fn plain_text(line: &str) -> String {
    let mut text = String::new();
    let mut rest = line;
    while let Some(start) = rest.find("](") {
        let Some(end) = rest[start..].find(')') else {
            break;
        };
        text.push_str(&rest[..start]);
        rest = &rest[start + end + 1..];
    }
    text.push_str(rest);
    let chars = text.chars().collect::<Vec<_>>();
    let is_word = |index: Option<usize>| {
        index
            .and_then(|i| chars.get(i))
            .is_some_and(|c| c.is_alphanumeric())
    };
    chars
        .iter()
        .enumerate()
        .filter(|&(i, &c)| match c {
            '*' | '`' | '[' => false,
            '_' => is_word(i.checked_sub(1)) && is_word(Some(i + 1)),
            _ => true,
        })
        .map(|(_, &c)| c)
        .collect()
}

// The tag must point to the code that is released
fn release_commit() -> Result<String> {
    let git = |args: &[&str]| -> Result<String> {
        let output = capture(Command::new("git").args(args))?;
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    };
    if !git(&["status", "--porcelain"])?.is_empty() {
        bail!("commit all changes before a release");
    }
    if git(&["branch", "--remotes", "--contains", "HEAD"])?.is_empty() {
        bail!("push the current commit before a release");
    }
    git(&["rev-parse", "HEAD"])
}

/// The release notes of the current version of an Android or web app
fn app_release_notes(app: &Path) -> Result<String> {
    let manifest = ["bob.toml", "Cargo.toml"]
        .iter()
        .map(|manifest| app.join(manifest))
        .find(|manifest| manifest.is_file())
        .with_context(|| format!("{} has no bob.toml or Cargo.toml", app.display()))?;
    let (_, version) = manifest_package(&manifest)?;
    release_notes(&fs::read_to_string(app.join("CHANGELOG.md"))?, &version)
        .with_context(|| format!("release notes of {}", app.display()))
}

/// The section of a version in a changelog
fn release_notes(changelog: &str, version: &str) -> Result<String> {
    let heading = format!("## [{version}]");
    let start = changelog
        .lines()
        .position(|line| line.starts_with(&heading))
        .with_context(|| format!("CHANGELOG.md has no {heading} section"))?;
    let notes = changelog
        .lines()
        .skip(start + 1)
        .take_while(|line| !line.starts_with("## ") && !is_link_reference(line))
        .collect::<Vec<_>>()
        .join("\n");
    let notes = notes.trim();
    if notes.is_empty() {
        bail!("the {heading} section of CHANGELOG.md is empty");
    }
    Ok(notes.to_owned())
}

fn is_link_reference(line: &str) -> bool {
    line.starts_with('[') && line.contains("]: ")
}

/// The `app_name` in the strings of an Android app
fn app_title(strings: &str) -> Result<String> {
    Regex::new(r#"<string name="app_name"[^>]*>([^<]+)<"#)?
        .captures(strings)
        .map(|captures| captures[1].to_owned())
        .context("strings.xml has no app_name")
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;
    use crate::Os;

    const CHANGELOG: &str = "# Changelog\n\n## [Unreleased]\n\n_Placeholder_\n\n\
        ## [1.1.0] - 2026-12-23\n\n### Added\n\n- Add a thing.\n\n\
        ## [1.0.0] - 2026-01-01\n\n_Initial release_\n\n\
        [Unreleased]: https://example.com/unreleased\n[1.1.0]: https://example.com/1.1.0\n";

    #[test]
    fn release_notes_read_the_section_of_the_version() -> Result<()> {
        assert_eq!(
            release_notes(CHANGELOG, "1.1.0")?,
            "### Added\n\n- Add a thing."
        );
        assert_eq!(release_notes(CHANGELOG, "1.0.0")?, "_Initial release_");
        assert!(release_notes(CHANGELOG, "1.1").is_err());
        assert!(release_notes(CHANGELOG, "2.0.0").is_err());
        Ok(())
    }

    #[test]
    fn play_release_notes_keep_whole_lines_without_headings() -> Result<()> {
        assert_eq!(
            play_release_notes(&release_notes(CHANGELOG, "1.1.0")?),
            "- Add a thing."
        );
        let notes = format!("### Added\n\n- {}\n- Second.\n", "a".repeat(495));
        assert_eq!(play_release_notes(&notes), format!("- {}", "a".repeat(495)));
        Ok(())
    }

    #[test]
    fn play_release_notes_are_plain_text() {
        assert_eq!(play_release_notes("_Initial release_"), "Initial release");
        assert_eq!(
            play_release_notes("- **Fix** the `snake_case` [list](https://example.com) *view*"),
            "- Fix the snake_case list view"
        );
    }

    // A version bump without a changelog section would fail its release
    #[test]
    fn every_changelog_has_notes_for_the_current_version() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        for platform in ["apps/android", "apps/web"] {
            for entry in fs::read_dir(root.join(platform))? {
                let app = entry?.path();
                if app.join("CHANGELOG.md").is_file() {
                    app_release_notes(&app)?;
                }
            }
        }
        Ok(())
    }

    #[test]
    fn every_app_in_the_release_workflows_has_release_notes() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        for (workflow, platform) in [
            ("android-release", "apps/android"),
            ("web-docker-release", "apps/web"),
        ] {
            let workflow = root.join(format!(".github/workflows/{workflow}.yaml"));
            let workflow = fs::read_to_string(workflow)?;
            let apps = workflow
                .lines()
                .skip_while(|line| line.trim() != "options:")
                .skip(1)
                .map_while(|line| line.trim().strip_prefix("- "))
                .collect::<Vec<_>>();
            assert!(!apps.is_empty());
            for app in apps {
                app_release_notes(&root.join(platform).join(app))?;
            }
        }
        Ok(())
    }

    #[test]
    fn android_tag_and_title_have_a_suffix_next_to_a_web_app() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let web = temp.path().join("apps/web/example");
        fs::create_dir_all(&web)?;
        fs::write(web.join("Dockerfile"), "")?;
        let xtask = Xtask {
            root: temp.path().to_path_buf(),
            os: Os::Macos,
        };
        assert_eq!(
            xtask.android_tag_and_title("example", "Example", "1.0.0"),
            (
                "example-android/v1.0.0".to_owned(),
                "Example Android v1.0.0".to_owned()
            )
        );
        assert_eq!(
            xtask.android_tag_and_title("other", "Other", "1.0.0"),
            ("other/v1.0.0".to_owned(), "Other v1.0.0".to_owned())
        );
        Ok(())
    }

    #[test]
    fn app_title_reads_app_name() -> Result<()> {
        let strings = r#"<string name="other">Other</string>
            <string name="app_name" translatable="false">RFID Viewer</string>"#;
        assert_eq!(app_title(strings)?, "RFID Viewer");
        assert!(app_title("<resources/>").is_err());
        Ok(())
    }
}
