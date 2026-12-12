/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! A minimal replacement for the [web-time](https://crates.io/crates/web-time) crate

#[cfg(not(target_family = "wasm"))]
pub use std::time::{Instant, SystemTime, SystemTimeError, UNIX_EPOCH};

#[cfg(target_family = "wasm")]
pub use web::{Instant, SystemTime, SystemTimeError, UNIX_EPOCH};

// std has no clocks on the web, the page has the monotonic `performance.now()` and the wall
// clock `Date.now()`.
#[cfg(target_family = "wasm")]
mod web {
    use std::ops::{Add, Sub};
    use std::time::Duration;

    use web_sys::Performance;

    thread_local! {
        static PERFORMANCE: Option<Performance> =
            web_sys::window().and_then(|window| window.performance());
    }

    /// Milliseconds since the time origin of the page.
    fn now() -> f64 {
        PERFORMANCE.with(|performance| performance.as_ref().map_or(0.0, Performance::now))
    }

    fn milliseconds(milliseconds: f64) -> Duration {
        Duration::from_secs_f64(milliseconds.max(0.0) / 1000.0)
    }

    /// A monotonic clock reading, the time since the page started.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub struct Instant(Duration);

    impl Instant {
        /// The current time.
        pub fn now() -> Self {
            Self(milliseconds(now()))
        }

        /// The time from an earlier instant to this one, zero when it is later.
        pub const fn duration_since(&self, earlier: Self) -> Duration {
            self.0.saturating_sub(earlier.0)
        }

        /// The time since this instant.
        pub fn elapsed(&self) -> Duration {
            Self::now().duration_since(*self)
        }
    }

    impl Add<Duration> for Instant {
        type Output = Self;

        fn add(self, duration: Duration) -> Self {
            Self(self.0 + duration)
        }
    }

    impl Sub for Instant {
        type Output = Duration;

        fn sub(self, earlier: Self) -> Duration {
            self.duration_since(earlier)
        }
    }

    /// A wall clock reading.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub struct SystemTime(Duration);

    /// The start of 1970 in UTC.
    pub const UNIX_EPOCH: SystemTime = SystemTime(Duration::ZERO);

    /// An earlier time was later than this one, by the duration.
    #[derive(Clone, Debug)]
    pub struct SystemTimeError(Duration);

    impl SystemTimeError {
        /// How much later the other time was.
        pub const fn duration(&self) -> Duration {
            self.0
        }
    }

    impl SystemTime {
        /// The current time, which unlike the monotonic clock keeps up while the device sleeps.
        pub fn now() -> Self {
            Self(milliseconds(js_sys::Date::now()))
        }

        /// The time from an earlier time to this one.
        pub fn duration_since(&self, earlier: Self) -> Result<Duration, SystemTimeError> {
            self.0
                .checked_sub(earlier.0)
                .ok_or_else(|| SystemTimeError(earlier.0 - self.0))
        }
    }
}
