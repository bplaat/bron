/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Finds and reads coordinates in all the ways that those can be printed on a sheet
//!
//! A pair of coordinates is kept as two short texts, which are always written in the same way:
//!
//! - `4422` `8219`: digits of the RD grid, of which the first and last can be left out
//! - `52.24123` `5.36312`: degrees, `52 13.598` with minutes and `52 13 35.9` with seconds
//! - `31U 663304` `5780984`: UTM
//! - `FT 63304` `80984`: MGRS

use std::ops::RangeInclusive;

use crate::utm;

/// The part of the RD grid with the Netherlands in it, in meters
const RD_X: RangeInclusive<u32> = 0..=299_999;
const RD_Y: RangeInclusive<u32> = 300_000..=649_999;
/// The Netherlands and the countries around it, a latitude is never a longitude here
const LATITUDES: RangeInclusive<f64> = 49.0..=55.0;
const LONGITUDES: RangeInclusive<f64> = 2.0..=9.0;
const NORTHINGS: RangeInclusive<u32> = 5_400_000..=6_199_999;
/// An id that is stuck to the coordinates has at most this many characters
const MAX_ID_LENGTH: usize = 6;
const MAX_SEPARATOR_LENGTH: usize = 8;
const MAX_PARTIAL_SEPARATOR_LENGTH: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Notation {
    /// RD without the first digit, with this number of digits
    Digits(usize),
    /// RD in meters
    Meters,
    /// RD in kilometers, or in meters with a mark for the thousands
    Kilometers,
    Mgrs,
    Utm,
    Degrees,
    Minutes,
    Seconds,
}

/// A number at the start of a text
struct Number {
    length: usize,
    text: String,
    mistakes: usize,
}

pub(crate) struct Match {
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) x: String,
    pub(crate) y: String,
    pub(crate) mistakes: usize,
    /// How sure it is that these are two numbers in this notation
    pub(crate) score: usize,
}

// MARK: Characters
/// Letters that look like a digit, and if it was a letter
pub(crate) const fn to_digit(char: char) -> Option<(char, bool)> {
    Some(match char {
        '0'..='9' => (char, false),
        'O' | 'o' | 'Q' | 'D' => ('0', true),
        'I' | 'l' | '|' | 'i' => ('1', true),
        'Z' | 'z' => ('2', true),
        'S' | 's' | '$' => ('5', true),
        'G' | 'b' => ('6', true),
        'B' => ('8', true),
        _ => return None,
    })
}

// A letter before or after a number that tells which one it is, the y is easily read as a v
const fn is_label(char: char) -> bool {
    matches!(char, 'x' | 'X' | 'y' | 'Y' | 'v' | 'V' | 'N' | 'E')
}

// The text recognition doesn't know the degree sign and reads it as a question mark
const fn is_mark(char: char) -> bool {
    matches!(char, '?' | '\u{b0}' | '\'' | '"' | '*')
}

const fn is_separator(char: char) -> bool {
    is_mark(char)
        || matches!(
            char,
            ' ' | '.' | ',' | '/' | '-' | ':' | ';' | '=' | '|' | '(' | ')'
        )
}

// The end of the marks, spaces and labels from this index
fn skip_separator(chars: &[char], start: usize) -> usize {
    let length = chars[start..]
        .iter()
        .take(MAX_SEPARATOR_LENGTH)
        .take_while(|&&char| is_separator(char) || is_label(char))
        .count();
    start + length
}

// Reads the parts of a number after each other
struct Reader<'a> {
    chars: &'a [char],
    at: usize,
    mistakes: usize,
}

impl Reader<'_> {
    // As many digits as possible, in which at most one is read as a letter
    fn digits(&mut self, count: RangeInclusive<usize>) -> Option<String> {
        let digits = self.chars[self.at..]
            .iter()
            .map_while(|&char| to_digit(char))
            .take(*count.end())
            .collect::<Vec<_>>();
        self.at += digits.len();
        self.mistakes += digits.iter().filter(|(_, mistake)| *mistake).count();
        (digits.len() >= *count.start() && self.mistakes <= 1)
            .then(|| digits.into_iter().map(|(digit, _)| digit).collect())
    }

    fn accept(&mut self, allowed: impl Fn(char) -> bool) -> bool {
        let found = self.chars.get(self.at).is_some_and(|&char| allowed(char));
        self.at += usize::from(found);
        found
    }

    // The point before the decimals, which is easily missed or has a space after it
    fn point(&mut self) -> bool {
        let found = self.accept(is_point);
        self.accept(|char| char == ' ') || found
    }

    // The degrees before their sign, which can be missed or read as a zero like in `0060`, `52013`
    // and `652`
    fn degrees(&mut self) -> Option<u32> {
        let run = self.digits(1..=6)?;
        let start = self.at - run.len();
        (1..=run.len().min(3)).rev().find_map(|length| {
            let degrees = run[..length].parse::<u32>().ok()?;
            let is_possible =
                LATITUDES.contains(&f64::from(degrees)) || LONGITUDES.contains(&f64::from(degrees));
            let rest = &run[length..];
            let sign = match rest.len() {
                0 | 2 => 0,
                1 | 3 if rest.starts_with('0') => 1,
                _ => return None,
            };
            self.at = start + length + sign;
            (is_possible && (self.marks() || !rest.is_empty())).then_some(degrees)
        })
    }

    // The marks between degrees, minutes and seconds
    fn marks(&mut self) -> bool {
        let start = self.at;
        while self.at < start + 3 && self.accept(|char| is_mark(char) || char == ' ') {}
        self.at > start
    }

    fn ends(&self) -> bool {
        !self.chars.get(self.at).is_some_and(char::is_ascii_digit)
    }
}

const fn is_point(char: char) -> bool {
    matches!(char, '.' | ',')
}

// MARK: Notations
impl Notation {
    /// All notations, the ones that fit less easily by accident are last
    pub(crate) const ALL: [Self; 10] = [
        Self::Digits(3),
        Self::Digits(4),
        Self::Digits(5),
        Self::Meters,
        Self::Kilometers,
        Self::Mgrs,
        Self::Utm,
        Self::Degrees,
        Self::Minutes,
        Self::Seconds,
    ];

    // Read one of the two numbers from the start of a text
    fn read(self, chars: &[char]) -> Option<Number> {
        let mut reader = Reader {
            chars,
            at: 0,
            mistakes: 0,
        };
        let text = match self {
            Self::Digits(digits) => reader.digits(digits..=digits)?,
            Self::Meters => {
                let digits = reader.digits(5..=6)?;
                format!("{digits:0>6}")
            }
            Self::Kilometers => {
                let whole = reader.digits(2..=3)?;
                // The point is easily missed, but a space can also be between two numbers
                if !reader.accept(is_point)
                    && !(whole.len() == 3 && reader.accept(|char| char == ' '))
                {
                    return None;
                }
                let decimals = reader.digits(1..=3)?;
                format!("{whole}.{decimals}")
            }
            Self::Mgrs => {
                let (column, row) = (*chars.first()?, *chars.get(1)?);
                utm::square_corner(column, row)?;
                reader.at = 2;
                reader.accept(|char| char == ' ');
                // The digits of both numbers can be stuck together
                let length = chars[reader.at..]
                    .iter()
                    .take_while(|char| char.is_ascii_digit())
                    .count();
                let length = if length > 5 { length / 2 } else { length };
                format!("{column}{row} {}", reader.digits(3.max(length)..=length)?)
            }
            Self::Utm => reader.digits(6..=7)?,
            Self::Degrees => {
                let degrees = reader.digits(1..=3)?;
                if !reader.point() {
                    return None;
                }
                let decimals = reader.digits(3..=8)?;
                format!("{}.{decimals}", degrees.parse::<u32>().ok()?)
            }
            Self::Minutes => {
                let degrees = reader.degrees()?;
                let minutes = reader.digits(1..=2)?;
                if !reader.point() {
                    return None;
                }
                let decimals = reader.digits(2..=5)?;
                format!("{degrees} {minutes}.{decimals}")
            }
            Self::Seconds => {
                let degrees = reader.degrees()?;
                let minutes = reader.digits(1..=2)?;
                if !reader.marks() {
                    // The mark can be missed, or read as a digit like in `5?47109.7`
                    let run = reader.chars[reader.at..]
                        .iter()
                        .take_while(|char| char.is_ascii_digit());
                    match run.count() {
                        2 => {}
                        3 => reader.at += 1,
                        _ => return None,
                    }
                }
                let seconds = reader.digits(1..=2)?;
                let decimals = if reader.accept(|char| is_point(char) || char == ' ') {
                    reader.digits(0..=3)?
                } else {
                    String::new()
                };
                let point = if decimals.is_empty() { "" } else { "." };
                format!("{degrees} {minutes} {seconds}{point}{decimals}")
            }
        };
        let stuck = matches!(self, Self::Digits(_) | Self::Meters | Self::Mgrs);
        (stuck || reader.ends()).then_some(Number {
            length: reader.at,
            text,
            mistakes: reader.mistakes,
        })
    }

    /// The two numbers as x and y or as latitude and longitude, when those are possible
    pub(crate) fn pair(self, first: &str, second: &str) -> Option<(String, String)> {
        let (first, second) = (first.to_string(), second.to_string());
        let complete = |first: String, second: String| {
            let is_pair = |x: &str, y: &str| {
                x.parse().is_ok_and(|x| RD_X.contains(&x))
                    && y.parse().is_ok_and(|y| RD_Y.contains(&y))
            };
            in_order(first, second, is_pair)
        };
        match self {
            Self::Digits(_) => Some((first, second)),
            Self::Meters => complete(first, second),
            Self::Kilometers => {
                let ((a, a_decimals), (b, b_decimals)) =
                    (first.split_once('.')?, second.split_once('.')?);
                if a_decimals.len() != b_decimals.len() {
                    None
                } else if a.len() == 2 && b.len() == 2 {
                    Some((format!("{a}{a_decimals}"), format!("{b}{b_decimals}")))
                } else {
                    let meters = |whole, decimals| format!("{whole:0>3}{decimals:0<3}");
                    complete(meters(a, a_decimals), meters(b, b_decimals))
                }
            }
            Self::Mgrs => {
                let digits = second.trim_start_matches(|char: char| !char.is_ascii_digit());
                (first.len() == digits.len() + 3).then(|| (first, digits.to_string()))
            }
            Self::Utm => {
                let is_pair = |x: &str, y: &str| {
                    x.len() == 6 && y.parse().is_ok_and(|y| NORTHINGS.contains(&y))
                };
                in_order(first, second, is_pair)
                    .map(|(easting, northing)| (format!("31U {easting}"), northing))
            }
            Self::Degrees | Self::Minutes | Self::Seconds => {
                let is_pair = |lat: &str, lon: &str| {
                    read_angle(lat).is_some_and(|lat| LATITUDES.contains(&lat))
                        && read_angle(lon).is_some_and(|lon| LONGITUDES.contains(&lon))
                };
                in_order(first, second, is_pair)
            }
        }
    }

    // The second number of a MGRS coordinate has no letters
    fn read_second(self, first: &Number, chars: &[char]) -> Option<Number> {
        let notation = match self {
            Self::Mgrs => Self::Digits(first.text.len() - 3),
            notation => notation,
        };
        notation
            .read(chars)
            .filter(|number| !chars.get(number.length).is_some_and(char::is_ascii_digit))
    }

    // The marks and the letter after an angle belong to it
    fn skip_end(self, chars: &[char], end: usize) -> usize {
        if !self.is_angle() {
            return end;
        }
        let rest = |at: usize, allowed: fn(char) -> bool| {
            at + chars[at..]
                .iter()
                .take_while(|&&char| allowed(char))
                .count()
        };
        let marks = rest(end, |char| is_mark(char) || char == ' ');
        match chars.get(marks) {
            Some('N' | 'E' | 'O')
                if !chars
                    .get(marks + 1)
                    .is_some_and(|char| char.is_alphanumeric()) =>
            {
                marks + 1
            }
            _ => rest(end, is_mark),
        }
    }

    /// Find both numbers in a text, an id at the start can be stuck to them
    pub(crate) fn find(self, chars: &[char]) -> Option<Match> {
        (0..chars.len())
            .filter(|&start| self.can_start(chars, start))
            .filter_map(|start| {
                let first = self.read(&chars[start..])?;
                let middle = start + first.length;
                let next = skip_separator(chars, middle);
                // Two times are not coordinates
                let has_label = chars[middle..next].iter().any(|&char| is_label(char));
                if self.is_partial() && next - middle > MAX_PARTIAL_SEPARATOR_LENGTH && !has_label {
                    return None;
                }
                let second = self.read_second(&first, &chars[next..])?;
                let end = next + second.length;
                // This could be an id and the first number
                let more = self == Self::Kilometers
                    && chars.get(end) == Some(&' ')
                    && chars[end + 1..]
                        .iter()
                        .take_while(|char| char.is_ascii_digit())
                        .count()
                        == 3;
                if more {
                    return None;
                }
                let (x, y) = self.pair(&first.text, &second.text)?;
                let mistakes = first.mistakes + second.mistakes;
                let whole = start == 0 || !chars[start - 1].is_alphanumeric();
                Some(Match {
                    start,
                    end: self.skip_end(chars, end),
                    x,
                    y,
                    mistakes,
                    score: if mistakes > 0 {
                        // Even with a mistake the other notations only fit on real places
                        if self.is_partial() {
                            0
                        } else {
                            self.weight() / 2
                        }
                    } else if next > middle {
                        self.weight()
                    } else {
                        usize::from(whole)
                    },
                })
            })
            .min_by_key(|found| found.mistakes)
    }

    /// How much a pair of numbers counts. Most notations only fit on places around the Netherlands,
    /// so those are not found by accident, while `164.530 477.880` is also twice three digits.
    pub(crate) const fn weight(self) -> usize {
        match self {
            Self::Digits(_) => 4,
            _ => 10,
        }
    }

    /// If the first digits are left out, so every number is possible
    pub(crate) const fn is_partial(self) -> bool {
        matches!(self, Self::Digits(_))
    }

    /// Remove the label of the coordinates from the end of the text before those, like `X:`
    pub(crate) fn trim_label(self, text: &str) -> &str {
        let trimmed = text.trim_end_matches([' ', ':', '=', '.']);
        let is_own_label = |char: char| is_label(char) && (self.is_angle() || !"NE".contains(char));
        match trimmed.strip_suffix(is_own_label) {
            Some(rest) if !rest.ends_with(char::is_alphanumeric) => rest,
            _ => text,
        }
    }

    /// If a text can be between two numbers, a line or slash is easily read as a letter
    pub(crate) fn is_between(text: &[char]) -> bool {
        text.len() <= 1
            || text
                .iter()
                .all(|&char| is_separator(char) || is_label(char))
    }

    /// If a text ends with the label of the y, which is then printed before the x
    pub(crate) fn has_y_label(self, text: &str) -> bool {
        let trimmed = text.trim_end_matches([' ', ':', '=', '.']);
        self.trim_label(text).len() < text.len() && trimmed.ends_with(['y', 'Y', 'v', 'V'])
    }

    const fn is_angle(self) -> bool {
        matches!(self, Self::Degrees | Self::Minutes | Self::Seconds)
    }

    fn can_start(self, chars: &[char], start: usize) -> bool {
        let alone = start == 0 || !chars[start - 1].is_alphanumeric();
        match self {
            Self::Digits(_) | Self::Meters => {
                start <= MAX_ID_LENGTH || (alone && chars[start].is_ascii_digit())
            }
            _ => alone,
        }
    }

    /// The first number at the end of a text, with its start
    pub(crate) fn find_last(self, chars: &[char]) -> Option<(usize, String)> {
        // The label of the second number can already be behind it
        let text = chars.iter().collect::<String>();
        let label = text.trim_end().rfind(' ').filter(|&at| {
            let word = text[at..].trim().chars().collect::<Vec<_>>();
            word.iter().any(|&char| is_label(char)) && Self::is_between(&word)
        });
        let chars = &chars[..label.map_or(chars.len(), |at| text[..at].chars().count())];
        (0..chars.len())
            .filter(|&start| {
                // A label can be against the number, like `N53`
                let is_start = |at: usize| at == 0 || !chars[at - 1].is_alphanumeric();
                is_start(start) || (is_label(chars[start - 1]) && is_start(start - 1))
            })
            .find_map(|start| {
                let number = self.read(&chars[start..])?;
                let end = self.skip_end(chars, start + number.length);
                (end == chars.len() && (number.mistakes == 0 || start == 0))
                    .then_some((start, number.text))
            })
    }

    /// The second number at the start of a text after the first number, with its end
    pub(crate) fn find_first(self, first: &str, chars: &[char]) -> Option<(usize, String)> {
        let first = Number {
            length: 0,
            text: first.to_string(),
            mistakes: 0,
        };
        // The zone is before the easting, which can be last
        let word = chars.iter().take_while(|&&char| char != ' ');
        let word = word.collect::<String>();
        let zone = if self == Self::Utm && is_zone(&word) {
            word.chars().count()
        } else {
            0
        };
        let start = skip_separator(chars, zone);
        let number = self.read_second(&first, &chars[start..])?;
        let end = self.skip_end(chars, start + number.length);
        let alone = end > start + number.length
            || chars.get(end).is_none_or(|char| !char.is_alphanumeric());
        alone.then_some((end, number.text))
    }
}

// Swap two numbers when only that makes a pair
fn in_order(
    first: String,
    second: String,
    is_pair: impl Fn(&str, &str) -> bool,
) -> Option<(String, String)> {
    if is_pair(&first, &second) {
        Some((first, second))
    } else {
        is_pair(&second, &first).then_some((second, first))
    }
}

// MARK: Positions
#[derive(Debug, PartialEq)]
pub(crate) enum Position {
    /// Digits of the RD grid
    Rd(String, String),
    /// A complete latitude and longitude
    Wgs84(f64, f64),
}

// The degrees of an angle like `52.24123`, `52 13.598` or `52 13 35.9`
fn read_angle(text: &str) -> Option<f64> {
    let mut degrees = 0.0;
    let mut unit = 1.0;
    for part in text.split(' ') {
        let value = part.parse::<f64>().ok()?;
        if unit < 1.0 && value >= 60.0 {
            return None;
        }
        degrees += value * unit;
        unit /= 60.0;
    }
    Some(degrees)
}

/// Read the two texts of a pair of coordinates, those can also be typed by the user
pub(crate) fn read_position(x: &str, y: &str) -> Option<Position> {
    let (x, y) = (x.trim(), y.trim());
    let is_digits = |text: &str| text.bytes().all(|byte| byte.is_ascii_digit());
    if is_digits(x) && is_digits(y) && (3..=5).contains(&x.len()) && (3..=5).contains(&y.len()) {
        return Some(Position::Rd(x.to_string(), y.to_string()));
    }
    let chars = |text: &str| text.chars().collect::<Vec<_>>();
    Notation::ALL.into_iter().skip(3).find_map(|notation| {
        let zone = x
            .split_once(' ')
            .filter(|(zone, _)| notation == Notation::Utm && is_zone(zone));
        let text = chars(zone.map_or(x, |(_, x)| x));
        let start = skip_separator(&text, 0);
        let (_, first) = notation.find_last(&text[start..])?;
        let y = chars(y);
        let (_, second) = notation
            .find_first(&first, &y)
            .filter(|(end, _)| *end == y.len())?;
        let (x, y) = notation.pair(&first, &second)?;
        Some(match notation {
            Notation::Utm => {
                let zone = if zone.is_some_and(|(zone, _)| zone.starts_with("32")) {
                    32
                } else {
                    31
                };
                let (lat, lon) = utm::to_wgs84(zone, x[4..].parse().ok()?, y.parse().ok()?);
                Position::Wgs84(lat, lon)
            }
            Notation::Mgrs => {
                let mut letters = x.chars();
                let (zone, easting, northing) =
                    utm::square_corner(letters.next()?, letters.next()?)?;
                let meters = |digits: &str| format!("{digits:0<5}").parse::<f64>().ok();
                let (lat, lon) =
                    utm::to_wgs84(zone, easting + meters(&x[3..])?, northing + meters(&y)?);
                Position::Wgs84(lat, lon)
            }
            Notation::Degrees | Notation::Minutes | Notation::Seconds => {
                Position::Wgs84(read_angle(&x)?, read_angle(&y)?)
            }
            _ => Position::Rd(x, y),
        })
    })
}

/// If a word is an UTM zone like `31U`, the U is often read as other characters
pub(crate) fn is_zone(word: &str) -> bool {
    (word.starts_with("31") || word.starts_with("32")) && (3..=4).contains(&word.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(notation: Notation, text: &str) -> String {
        let chars = text.chars().collect::<Vec<_>>();
        notation.find(&chars).map_or_else(String::new, |found| {
            let part = |range: std::ops::Range<usize>| chars[range].iter().collect::<String>();
            format!(
                "{}[{}|{}]{}",
                part(0..found.start),
                found.x,
                found.y,
                part(found.end..chars.len())
            )
        })
    }

    #[test]
    fn test_find() {
        for (notation, text, expected) in [
            (
                Notation::Seconds,
                "52013'24.1\"N 652'52.1\"E",
                "[52 13 24.1|6 52 52.1]",
            ),
            (
                Notation::Digits(4),
                "16*:4581 8067 Bord",
                "16*:[4581|8067] Bord",
            ),
            (Notation::Digits(4), "1 44228219", "1 [4422|8219]"),
            (
                Notation::Digits(4),
                "Hek x=6827 v=4933",
                "Hek x=[6827|4933]",
            ),
            (Notation::Meters, "164530 477880", "[164530|477880]"),
            // The y can be first and the x can be smaller than 100 km
            (Notation::Meters, "477880 164530", "[164530|477880]"),
            (Notation::Meters, "85123 446789", "[085123|446789]"),
            (
                Notation::Meters,
                "X: 164530  Y: 477880",
                "X: [164530|477880]",
            ),
            (Notation::Meters, "164530 277880", ""),
            (
                Notation::Kilometers,
                "1 164.530 / 477.880 Hek",
                "1 [164530|477880] Hek",
            ),
            (Notation::Kilometers, "164,53 477,88", "[164530|477880]"),
            (
                Notation::Kilometers,
                "112 164 530 477 880",
                "112 [164530|477880]",
            ),
            (Notation::Kilometers, "64,53 77,88", "[6453|7788]"),
            (
                Notation::Degrees,
                "1 52.24123, 5.36312 Hek",
                "1 [52.24123|5.36312] Hek",
            ),
            (Notation::Degrees, "52 25973. 5.39736", "[52.25973|5.39736]"),
            (
                Notation::Degrees,
                "52, 25973 5, 39736",
                "[52.25973|5.39736]",
            ),
            (Notation::Degrees, "5,39736 52,25973", "[52.25973|5.39736]"),
            (
                Notation::Minutes,
                "N 52? 13.598' E 005? 10.249' Hek",
                "N [52 13.598|5 10.249] Hek",
            ),
            (
                Notation::Minutes,
                "N 52? 13,540'  005? 11.335",
                "N [52 13.540|5 11.335]",
            ),
            (Notation::Minutes, "52? 73.598' 5? 10.249'", ""),
            (
                Notation::Seconds,
                "52?18'02.9'N 5?32'11\"E Hek",
                "[52 18 02.9|5 32 11] Hek",
            ),
            (
                Notation::Utm,
                "31U 663304 5780984",
                "31U [31U 663304|5780984]",
            ),
            (
                Notation::Mgrs,
                "31U FT 63304 80984 Hek",
                "31U [FT 63304|80984] Hek",
            ),
            (Notation::Mgrs, "31UFT6330480984", ""),
            (Notation::Mgrs, "FT6330480984", "[FT 63304|80984]"),
        ] {
            assert_eq!(find(notation, text), expected, "{text}");
        }
    }

    #[test]
    fn test_find_last() {
        let find = |notation: Notation, text: &str| {
            let chars = text.chars().collect::<Vec<_>>();
            notation.find_last(&chars).map(|(_, number)| number)
        };
        let minutes = find(Notation::Minutes, "N 53? 11.051'");
        assert_eq!(minutes.as_deref(), Some("53 11.051"));
        let minutes = find(Notation::Minutes, "Post 2 N53? 12.263\"");
        assert_eq!(minutes.as_deref(), Some("53 12.263"));
        let digits = find(Notation::Digits(4), "X: 2466 Y:");
        assert_eq!(digits.as_deref(), Some("2466"));
    }

    #[test]
    fn test_read_position() {
        let rd = |x: &str, y: &str| Some(Position::Rd(x.to_string(), y.to_string()));
        assert_eq!(read_position("4422", "8219"), rd("4422", "8219"));
        assert_eq!(read_position(" 164.530", "477.880"), rd("164530", "477880"));
        assert_eq!(read_position("85123", "446789"), rd("085123", "446789"));
        for (x, y) in [
            ("", ""),
            ("44", "82"),
            ("Boom", "8219"),
            ("4422", "82 Boom"),
            ("99 17.559", "5 13.006"),
            ("52 77.559", "5 13.006"),
            ("52.24123", "95.36312"),
            ("31U 163304", "9780984"),
        ] {
            assert_eq!(read_position(x, y), None);
        }
        // The same place in every notation
        for (x, y) in [
            ("52.155174", "5.387206"),
            ("52 09.3104", "5 23.2324"),
            ("N 52\u{b0} 09.3104'", "E 005\u{b0} 23.2324'"),
            ("52 09 18.63", "5 23 13.94"),
            ("31U 663304", "5780984"),
            ("663304", "5780984"),
            ("FT 63304", "80984"),
        ] {
            let Some(Position::Wgs84(lat, lon)) = read_position(x, y) else {
                panic!("{x} {y}");
            };
            assert!((lat - 52.155_174).abs() < 1e-4, "{x} {lat}");
            assert!((lon - 5.387_206).abs() < 1e-4, "{y} {lon}");
        }
    }
}
