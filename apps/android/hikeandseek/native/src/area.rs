/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Finds the complete RD coordinates of a sheet, on which the first and last digits are left out
//!
//! With the last 5 digits of the meters, or a part of those, the same place repeats every 100
//! kilometers. The town names on the sheet tell which place is right, or else the user does.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::coords::{Position, read_position};
use crate::parser::{Group, Id};
use crate::{rd, towns};

/// The distance between places with the same digits, in meters
const SQUARE: f64 = 100_000.0;
/// The squares of the RD grid with the Netherlands in it, as first digits of the x and y
const SQUARES_X: std::ops::RangeInclusive<i64> = 0..=2;
const SQUARES_Y: std::ops::RangeInclusive<i64> = 3..=6;
/// Towns that are named on the sheet are at most this many meters from the checkpoints
const MAX_TOWN_DISTANCE: f64 = 20_000.0;
/// The name of one town can also be a normal word
const MIN_TOWNS: usize = 2;
/// Places without a town within this many meters are in the sea or in another country
const MAX_EMPTY_DISTANCE: f64 = 8_000.0;
const MAX_LETTER_GAPS: usize = 3;
/// A strange number would make the list of missing ids endless
const MAX_GAPS: usize = 20;
/// Checkpoints this many times further from the middle than most others are probably misread
const OUTLIER_FACTOR: f64 = 2.5;
/// The colors of the groups of ids, those have white text on them
const COLORS: [&str; 6] = [
    "#2979ff", "#9c27b0", "#d65a00", "#00796b", "#c2185b", "#6d4c41",
];

#[derive(Deserialize)]
pub(crate) struct Request {
    pub(crate) points: Vec<RequestPoint>,
    /// The names of towns on the sheet
    #[serde(default)]
    pub(crate) towns: Vec<String>,
    /// The first digits of the x and y, when these are already known
    #[serde(default)]
    pub(crate) square: Option<(i64, i64)>,
    /// The digits after the ones on the sheet
    #[serde(default)]
    pub(crate) suffix: String,
}

#[derive(Deserialize)]
pub(crate) struct RequestPoint {
    pub(crate) id: String,
    pub(crate) x: String,
    pub(crate) y: String,
}

#[derive(Serialize)]
pub(crate) struct Response {
    /// The first digits of the x and y, none when it is not known where the checkpoints are and
    /// the places are only right relative to each other
    pub(crate) square: Option<(i64, i64)>,
    /// The coordinates are complete, so there is no area to choose
    pub(crate) complete: bool,
    /// All areas where the checkpoints can be, sorted by town
    pub(crate) areas: Vec<Area>,
    /// The closest town to the middle of the checkpoints
    pub(crate) town: Option<&'static str>,
    /// The ids that are skipped in the numbering
    pub(crate) missing: Vec<String>,
    pub(crate) points: Vec<Place>,
}

#[derive(Serialize)]
pub(crate) struct Area {
    pub(crate) square: (i64, i64),
    pub(crate) town: &'static str,
    /// The middle of the checkpoints in this area
    pub(crate) lat: f64,
    pub(crate) lon: f64,
}

#[derive(Serialize)]
pub(crate) struct Place {
    pub(crate) x: i64,
    pub(crate) y: i64,
    pub(crate) lat: f64,
    pub(crate) lon: f64,
    /// Every group of ids on a sheet has its own color, like `#2979ff`
    pub(crate) color: &'static str,
    pub(crate) outlier: bool,
    pub(crate) duplicate: bool,
}

// The meters inside a square of 100 kilometers, and if the first digits are left out
fn to_meters(digits: &str, suffix: &str) -> (f64, bool) {
    let digits = digits.trim();
    let complete = digits.len() >= 6;
    let mut meters = digits.to_string();
    if digits.len() < 5 {
        meters.push_str(suffix);
        while meters.len() < 5 {
            meters.push('0');
        }
        meters.truncate(5);
    }
    (meters.parse().unwrap_or_default(), !complete)
}

// Where the checkpoints start when they cross the border of a square, after the largest gap
fn find_start(values: &[f64]) -> f64 {
    let mut values = values.to_vec();
    values.sort_by(f64::total_cmp);
    let (Some(&first), Some(&last)) = (values.first(), values.last()) else {
        return 0.0;
    };
    let mut start = first;
    let mut largest = first + SQUARE - last;
    for pair in values.windows(2) {
        if pair[1] - pair[0] > largest {
            largest = pair[1] - pair[0];
            start = pair[1];
        }
    }
    start
}

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(f64::total_cmp);
    values.get(values.len() / 2).copied().unwrap_or_default()
}

// The meters of an axis without the first digits, continuing in the next square
fn unwrap_axis(values: &[(f64, bool)]) -> Vec<f64> {
    let partial = values
        .iter()
        .filter(|(_, partial)| *partial)
        .map(|(meters, _)| *meters)
        .collect::<Vec<_>>();
    let start = find_start(&partial);
    values
        .iter()
        .map(|&(meters, partial)| {
            if partial && meters < start {
                meters + SQUARE
            } else {
                meters
            }
        })
        .collect()
}

pub(crate) fn resolve(request: &Request) -> Response {
    let positions = request
        .points
        .iter()
        .map(|point| read_position(&point.x, &point.y))
        .collect::<Vec<_>>();
    let (x_axis, y_axis): (Vec<_>, Vec<_>) = positions
        .iter()
        .map(|position| match position {
            Some(Position::Rd(x, y)) => {
                (to_meters(x, &request.suffix), to_meters(y, &request.suffix))
            }
            Some(Position::Wgs84(lat, lon)) => {
                let (x, y) = rd::from_wgs84(*lat, *lon);
                ((x, false), (y, false))
            }
            None => ((0.0, true), (0.0, true)),
        })
        .unzip();
    let (xs, ys) = (unwrap_axis(&x_axis), unwrap_axis(&y_axis));
    let middle = |axis: &[(f64, bool)], meters: &[f64]| {
        median(
            axis.iter()
                .zip(meters)
                .filter(|((_, partial), _)| *partial)
                .map(|(_, meters)| *meters)
                .collect(),
        )
    };
    let (middle_x, middle_y) = (middle(&x_axis, &xs), middle(&y_axis, &ys));

    let middle_of =
        |(x, y): (i64, i64)| (x as f64 * SQUARE + middle_x, y as f64 * SQUARE + middle_y);
    let distance = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).hypot(a.1 - b.1);
    // Checkpoints that cross a border can start in the square before the Netherlands
    let mut areas = (*SQUARES_X.start() - 1..=*SQUARES_X.end())
        .flat_map(|x| (*SQUARES_Y.start() - 1..=*SQUARES_Y.end()).map(move |y| (x, y)))
        .filter_map(|square| {
            let (x, y) = middle_of(square);
            let (town, distance) = towns::nearest(x, y)?;
            let (lat, lon) = rd::to_wgs84(x, y);
            (distance < MAX_EMPTY_DISTANCE).then_some(Area {
                square,
                town: town.name,
                lat,
                lon,
            })
        })
        .collect::<Vec<_>>();
    areas.sort_by_key(|area| area.town);

    let named = towns::all()
        .filter(|town| request.towns.iter().any(|name| name == town.name))
        .collect::<Vec<_>>();
    let count_named = |square: (i64, i64)| {
        named
            .iter()
            .filter(|town| distance(middle_of(square), (town.x, town.y)) < MAX_TOWN_DISTANCE)
            .map(|town| town.name)
            .collect::<BTreeSet<_>>()
            .len()
    };
    let by_town = areas
        .iter()
        .map(|area| (count_named(area.square), area.square))
        .filter(|(count, _)| *count >= MIN_TOWNS)
        .max_by_key(|(count, _)| *count);
    // Complete coordinates don't need an area
    let is_complete = |axis: &[(f64, bool)]| axis.iter().all(|(_, partial)| !partial);
    let is_all_complete = !x_axis.is_empty() && is_complete(&x_axis) && is_complete(&y_axis);
    let known = request
        .square
        .or(by_town.map(|(_, square)| square))
        .or(is_all_complete.then_some((0, 0)));
    let square = known
        .or(areas.first().map(|area| area.square))
        .unwrap_or_default();

    let complete = |axis: &[(f64, bool)], meters: &[f64], square: i64| {
        axis.iter()
            .zip(meters)
            .map(|((_, partial), meters)| {
                meters
                    + if *partial {
                        square as f64 * SQUARE
                    } else {
                        0.0
                    }
            })
            .collect::<Vec<_>>()
    };
    let (xs, ys) = (
        complete(&x_axis, &xs, square.0),
        complete(&y_axis, &ys, square.1),
    );
    let (middle_x, middle_y) = (median(xs.clone()), median(ys.clone()));
    let distances = xs
        .iter()
        .zip(&ys)
        .map(|(x, y)| (x - middle_x).hypot(y - middle_y))
        .collect::<Vec<_>>();
    // With a few checkpoints it isn't known what is normal
    let limit = if distances.len() < 8 {
        f64::INFINITY
    } else {
        let mut sorted = distances.clone();
        sorted.sort_by(f64::total_cmp);
        sorted[sorted.len() * 3 / 4] * OUTLIER_FACTOR
    };

    let group_of = |id: &str| Id::parse(id).map(|id| id.group);
    let groups = request
        .points
        .iter()
        .filter_map(|point| group_of(&point.id));
    let groups = groups.collect::<BTreeSet<_>>();
    let mut ids = BTreeMap::<String, usize>::new();
    for point in &request.points {
        *ids.entry(normalize_id(&point.id)).or_default() += 1;
    }
    Response {
        square: known,
        complete: is_all_complete,
        areas,
        town: known
            .and_then(|_| towns::nearest(middle_x, middle_y))
            .map(|(town, _)| town.name),
        missing: find_missing(&request.points),
        points: request
            .points
            .iter()
            .zip(positions)
            .zip(xs.iter().zip(&ys).zip(&distances))
            .map(|((point, position), ((&x, &y), &distance))| {
                let (lat, lon) = match position {
                    Some(Position::Wgs84(lat, lon)) => (lat, lon),
                    _ => rd::to_wgs84(x, y),
                };
                Place {
                    x: x as i64,
                    y: y as i64,
                    lat,
                    lon,
                    color: group_of(&point.id)
                        .and_then(|group| groups.iter().position(|&other| other == group))
                        .map_or(COLORS[0], |index| COLORS[index % COLORS.len()]),
                    outlier: distance > limit,
                    duplicate: ids
                        .get(&normalize_id(&point.id))
                        .is_some_and(|&count| count > 1),
                }
            })
            .collect(),
    }
}

fn normalize_id(id: &str) -> String {
    Id::parse(id).map_or_else(|| id.trim().to_uppercase(), |id| id.to_string())
}

fn find_missing(points: &[RequestPoint]) -> Vec<String> {
    let ids = points
        .iter()
        .filter_map(|point| Id::parse(&point.id))
        .collect::<Vec<_>>();
    let mut missing = Vec::new();
    for (index, id) in ids.iter().enumerate() {
        if ids[..index].iter().any(|other| other.group == id.group) {
            continue;
        }
        let numbers = ids
            .iter()
            .filter(|other| other.group == id.group)
            .map(|other| other.number)
            .collect::<BTreeSet<_>>();
        if let (Some(&first), Some(&last)) = (numbers.first(), numbers.last()) {
            let gaps = (first..last)
                .filter(|number| !numbers.contains(number))
                .take(MAX_GAPS)
                .collect::<Vec<_>>();
            // There are only a few letters, so a lot of missing ones means that one is misread
            if id.group != Group::Letter || gaps.len() <= MAX_LETTER_GAPS {
                missing.extend(
                    gaps.into_iter()
                        .map(|number| id.with_number(number).to_string()),
                );
            }
        }
    }
    missing
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(points: &[(&str, &str, &str)]) -> Request {
        Request {
            points: points
                .iter()
                .map(|(id, x, y)| RequestPoint {
                    id: id.to_string(),
                    x: x.to_string(),
                    y: y.to_string(),
                })
                .collect(),
            towns: Vec::new(),
            square: None,
            suffix: String::new(),
        }
    }

    fn places(response: &Response) -> Vec<(i64, i64)> {
        response
            .points
            .iter()
            .map(|place| (place.x, place.y))
            .collect()
    }

    #[test]
    fn test_unknown_area() {
        let response = resolve(&request(&[("1", "6453", "7788")]));
        assert!(response.square.is_none() && response.town.is_none());
        let towns = response
            .areas
            .iter()
            .map(|area| area.town)
            .collect::<Vec<_>>();
        assert!(towns.len() > 3 && towns.is_sorted());
    }

    #[test]
    fn test_towns() {
        let mut request = request(&[("1", "6453", "7788")]);
        // Houten and Horst are also normal words, Horst exists twice as well
        for (names, square) in [
            (vec!["Houten", "Horst"], None),
            (vec!["Ermelo", "Houten"], None),
            (vec!["Ermelo", "Houten", "Nijkerk", "Putten"], Some((1, 4))),
        ] {
            request.towns = names.into_iter().map(str::to_string).collect();
            assert_eq!(resolve(&request).square, square);
        }
        assert_eq!(places(&resolve(&request)), [(164_530, 477_880)]);
    }

    #[test]
    fn test_square() {
        let mut request = request(&[("1", "4422", "8219")]);
        request.square = Some((1, 3));
        let response = resolve(&request);
        assert!(response.town.is_some());
        let place = &response.points[0];
        assert!((place.lat - 51.42872).abs() < 1e-4 && (place.lon - 5.2322).abs() < 1e-4);
        let area = response
            .areas
            .iter()
            .find(|area| area.square == (1, 3))
            .unwrap();
        assert!((area.lat - place.lat).abs() < 1e-9 && (area.lon - place.lon).abs() < 1e-9);
    }

    #[test]
    fn test_complete_coordinates() {
        let response = resolve(&request(&[("1", "164530", "477880")]));
        assert!(response.square.is_some() && response.town.is_some());
        assert!(response.complete);
        assert_eq!(places(&response), [(164_530, 477_880)]);
        // A GPS position keeps its own latitude and longitude
        let response = resolve(&request(&[("1", "52 09.310", "5 23.232")]));
        assert!(response.complete && response.town == Some("Amersfoort"));
        assert!((response.points[0].lat - 52.155_166_7).abs() < 1e-6);
        let mixed = request(&[("1", "52 09.310", "5 23.232"), ("2", "5500", "6300")]);
        assert!(!resolve(&mixed).complete);
    }

    #[test]
    fn test_precisions() {
        for (x, y) in [
            ("442", "821"),
            ("4422", "8219"),
            ("44221", "82194"),
            ("144221", "382194"),
        ] {
            let mut request = request(&[("1", x, y)]);
            request.square = Some((1, 3));
            let response = resolve(&request);
            let (x, y) = places(&response)[0];
            assert!((x - 144_221).abs() < 100 && (y - 382_194).abs() < 100);
        }
        let mut request = request(&[("1", "4422", "8219")]);
        request.square = Some((1, 3));
        request.suffix = "5".to_string();
        assert_eq!(places(&resolve(&request)), [(144_225, 382_195)]);
        request.square = Some((2, 4));
        assert_eq!(places(&resolve(&request)), [(244_225, 482_195)]);
    }

    #[test]
    fn test_square_border() {
        // Tilburg and Den Bosch are around x 133 and 149, Nijmegen and Arnhem around y 428 and 443
        let mut border = request(&[("1", "4900", "9800"), ("2", "5000", "0150")]);
        border.square = Some((1, 3));
        let response = resolve(&border);
        assert_eq!(places(&response), [(149_000, 398_000), (150_000, 401_500)]);
        let mut request = request(&[("1", "9800", "9500"), ("2", "0100", "9600")]);
        request.square = Some((0, 3));
        assert_eq!(
            places(&resolve(&request)),
            [(98_000, 395_000), (101_000, 396_000)]
        );
    }

    #[test]
    fn test_warnings() {
        let mut points = (1..=10)
            .filter(|id| *id != 4)
            .map(|id| (id.to_string(), format!("44{id:02}"), format!("82{id:02}")))
            .collect::<Vec<_>>();
        points[8].1 = "9410".to_string();
        points.push(("9.".to_string(), "4409".to_string(), "8209".to_string()));
        let points = points
            .iter()
            .map(|(id, x, y)| (id.as_str(), x.as_str(), y.as_str()))
            .collect::<Vec<_>>();
        let response = resolve(&request(&points));
        assert_eq!(response.missing, ["4"]);
        let marked = |mark: fn(&Place) -> bool| {
            (0..points.len())
                .filter(|&index| mark(&response.points[index]))
                .collect::<Vec<_>>()
        };
        assert_eq!(marked(|place| place.outlier), [8]);
        assert_eq!(marked(|place| place.duplicate), [7, 9]);
    }

    #[test]
    fn test_colors() {
        let points = ["P2", "12", "B", "A7", "3", "?"].map(|id| (id, "4422", "8219"));
        let response = resolve(&request(&points));
        let colors = response.points.iter().map(|place| place.color);
        assert_eq!(
            colors.collect::<Vec<_>>(),
            [3, 0, 1, 2, 0, 0].map(|index| COLORS[index])
        );
    }

    #[test]
    fn test_empty() {
        assert!(resolve(&request(&[])).points.is_empty());
    }
}
