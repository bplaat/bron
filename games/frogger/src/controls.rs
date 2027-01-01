// Copyright (c) 2026 Bastiaan van der Plaat
// SPDX-License-Identifier: MIT

use plaatengine::PIXELS_PER_LINE;
use plaatengine::math::Vec2;

/// The seconds between the events of one scroll gesture.
const GESTURE_GAP: f64 = 0.18;

fn direction(x: f32, y: f32) -> Option<(i32, i32)> {
    if !x.is_finite() || !y.is_finite() || x.abs().max(y.abs()) < 24.0 {
        return None;
    }
    Some(if x.abs() > y.abs() {
        (if x > 0.0 { 1 } else { -1 }, 0)
    } else {
        (0, if y < 0.0 { 1 } else { -1 })
    })
}

pub(super) fn swipe(start: Vec2, end: Vec2) -> Option<(i32, i32)> {
    direction(end.x - start.x, end.y - start.y)
}

#[derive(Default)]
pub(super) struct Scroll {
    x: f32,
    y: f32,
    last: Option<f64>,
    consumed: bool,
    precise: bool,
}

impl Scroll {
    /// Follows the wheel motion of an update in lines at a time in seconds, precise motion comes
    /// from trackpads.
    pub(super) fn update(&mut self, lines: Vec2, precise: bool, now: f64) -> Option<(i32, i32)> {
        let (x, y) = if precise {
            (lines.x * PIXELS_PER_LINE, lines.y * PIXELS_PER_LINE)
        } else {
            (lines.x * 24.0, lines.y * 24.0)
        };
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        if precise != self.precise || self.last.is_some_and(|last| now - last > GESTURE_GAP) {
            *self = Self::default();
        }
        self.precise = precise;
        self.last = Some(now);
        // One precise-scroll gesture makes one hop, including its momentum tail.
        if self.consumed {
            return None;
        }
        self.x += x;
        self.y += y;
        let movement = direction(self.x, self.y)?;
        self.x = 0.0;
        self.y = 0.0;
        self.consumed = precise;
        Some(movement)
    }
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use plaatengine::math::vec2;

    use super::*;

    fn pixels(x: f32, y: f32) -> Vec2 {
        vec2(x, y) / PIXELS_PER_LINE
    }

    #[test]
    fn taps_and_swipes_work_in_all_directions() {
        let origin = vec2(100.0, 100.0);
        assert_eq!(swipe(origin, vec2(105.0, 110.0)), None);
        for (x, y, expected) in [
            (140.0, 105.0, (1, 0)),
            (60.0, 105.0, (-1, 0)),
            (105.0, 60.0, (0, 1)),
            (105.0, 140.0, (0, -1)),
        ] {
            assert_eq!(swipe(origin, vec2(x, y)), Some(expected));
        }
    }

    #[test]
    fn trackpad_motion_accumulates_and_momentum_does_not_repeat() {
        let mut scroll = Scroll::default();
        assert_eq!(scroll.update(pixels(8.0, 0.0), true, 0.0), None);
        assert_eq!(scroll.update(pixels(8.0, 0.0), true, 0.0), None);
        assert_eq!(scroll.update(pixels(8.0, 0.0), true, 0.0), Some((1, 0)));
        assert_eq!(scroll.update(pixels(100.0, 0.0), true, 0.02), None);
        assert_eq!(scroll.update(pixels(0.0, -24.0), true, 0.25), Some((0, 1)));
    }

    #[test]
    fn wheels_are_repeatable_and_invalid_motion_is_ignored() {
        let mut scroll = Scroll::default();
        assert_eq!(scroll.update(vec2(f32::NAN, 0.0), true, 0.0), None);
        for _ in 0..2 {
            assert_eq!(scroll.update(vec2(0.0, 1.0), false, 0.0), Some((0, -1)));
        }
    }
}
