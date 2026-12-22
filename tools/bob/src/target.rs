/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::env::consts;

/// An operating system or environment that programs run on
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Os {
    Macos,
    Ios,
    Android,
    Web,
    Windows,
    Linux,
}

impl Os {
    /// The computer itself
    pub(crate) const HOST: Self = if cfg!(target_os = "macos") {
        Self::Macos
    } else if cfg!(windows) {
        Self::Windows
    } else {
        Self::Linux
    };

    pub(crate) const fn is_apple(self) -> bool {
        matches!(self, Self::Macos | Self::Ios)
    }

    pub(crate) const fn exe_suffix(self) -> &'static str {
        match self {
            Self::Web => ".wasm",
            Self::Windows => ".exe",
            _ => "",
        }
    }

    pub(crate) const fn dll_suffix(self) -> &'static str {
        match self {
            Self::Macos | Self::Ios => ".dylib",
            Self::Windows => ".dll",
            Self::Web => ".wasm",
            Self::Android | Self::Linux => ".so",
        }
    }
}

/// A Rust target triple, with the lowest OS version that the program supports
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Target {
    pub triple: String,
    pub os_version: Option<String>,
}

impl Target {
    /// Parses a target triple, one for Android can end with an API level
    pub(crate) fn parse(target: &str) -> Self {
        let triple = if target.contains("-linux-android") && !target.ends_with("androideabi") {
            target.trim_end_matches(|char: char| char.is_ascii_digit())
        } else {
            target
        };
        Self {
            triple: triple.to_string(),
            os_version: target
                .strip_prefix(triple)
                .filter(|version| !version.is_empty())
                .map(str::to_string),
        }
    }

    pub(crate) fn new(triple: &str, os_version: impl ToString) -> Self {
        Self {
            triple: triple.to_string(),
            os_version: Some(os_version.to_string()),
        }
    }

    pub(crate) fn os(&self) -> Os {
        let triple = &self.triple;
        if triple.contains("-apple-ios") {
            Os::Ios
        } else if triple.contains("-apple-") {
            Os::Macos
        } else if triple.contains("-android") {
            Os::Android
        } else if triple.starts_with("wasm") {
            Os::Web
        } else if triple.contains("-windows-") {
            Os::Windows
        } else {
            Os::Linux
        }
    }

    pub(crate) fn arch(&self) -> &str {
        self.triple.split('-').next().unwrap_or(consts::ARCH)
    }

    /// The target for clang, which has the OS version in its name
    pub(crate) fn clang(&self) -> String {
        let version = self.os_version.as_deref().unwrap_or_default();
        match self.os() {
            Os::Macos if !version.is_empty() => format!("{}-apple-macos{version}", self.arch()),
            Os::Ios => {
                let simulator = if self.triple.ends_with("-sim") {
                    "-simulator"
                } else {
                    ""
                };
                format!("{}-apple-ios{version}{simulator}", self.arch())
            }
            Os::Android => format!("{}{version}", self.triple),
            _ => self.triple.clone(),
        }
    }
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_android_api_levels() {
        let target = Target::parse("aarch64-linux-android26");
        assert_eq!(target, Target::new("aarch64-linux-android", 26));
        assert_eq!(target.clang(), "aarch64-linux-android26");
        assert_eq!(target.os(), Os::Android);
        assert_eq!(
            Target::parse("wasm32-unknown-unknown").clang(),
            "wasm32-unknown-unknown"
        );
    }

    #[test]
    fn gives_clang_the_os_version() {
        let clang = |triple, version| Target::new(triple, version).clang();
        assert_eq!(
            clang("aarch64-apple-ios-sim", "15.0"),
            "aarch64-apple-ios15.0-simulator"
        );
        assert_eq!(
            clang("x86_64-apple-darwin", "11.0"),
            "x86_64-apple-macos11.0"
        );
        assert_eq!(
            Target::parse("x86_64-apple-darwin").clang(),
            "x86_64-apple-darwin"
        );
    }
}
