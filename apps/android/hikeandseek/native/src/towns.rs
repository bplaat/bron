/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! The towns of the Netherlands, to recognize and name the area of a sheet

use std::collections::BTreeSet;

/// The names with RD coordinates in units of 100 meters, updated by the tools crate
const TOWNS: &str = include_str!("towns.tsv");
/// Shorter names are often a normal word
const MIN_NAME_LENGTH: usize = 4;

pub(crate) struct Town {
    pub(crate) name: &'static str,
    pub(crate) x: f64,
    pub(crate) y: f64,
}

pub(crate) fn all() -> impl Iterator<Item = Town> {
    TOWNS.lines().filter_map(|line| {
        let mut fields = line.split('\t');
        Some(Town {
            name: fields.next()?,
            x: fields.next()?.parse::<f64>().ok()? * 100.0,
            y: fields.next()?.parse::<f64>().ok()? * 100.0,
        })
    })
}

/// The closest town with its distance in meters
pub(crate) fn nearest(x: f64, y: f64) -> Option<(Town, f64)> {
    all()
        .map(|town| {
            let distance = (town.x - x).hypot(town.y - y);
            (town, distance)
        })
        .min_by(|(_, a), (_, b)| a.total_cmp(b))
}

/// The names of towns in texts
pub(crate) fn find_names<'a>(texts: impl Iterator<Item = &'a str>) -> Vec<String> {
    let names = all().map(|town| town.name).collect::<BTreeSet<_>>();
    let mut found = BTreeSet::new();
    for text in texts {
        let words = text
            .split(|char: char| !char.is_alphanumeric() && char != '-' && char != '\'')
            .filter(|word| !word.is_empty())
            .collect::<Vec<_>>();
        for start in 0..words.len() {
            for end in start + 1..=words.len().min(start + 4) {
                // The recognition reads an ij often as ii
                let name = words[start..end].join(" ").replace("ii", "ij");
                if name.len() >= MIN_NAME_LENGTH && names.contains(name.as_str()) {
                    found.insert(name);
                }
            }
        }
    }
    found.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_nearest() {
        let (town, distance) = nearest(174_000.0, 477_800.0).unwrap();
        assert_eq!(town.name, "Ermelo");
        assert!(distance < 100.0);
    }

    #[test]
    fn test_find_names() {
        let texts = [
            "Station Ermelo. Putten en Niikerk",
            "Boom bij Den Helder",
            "linker boom",
        ];
        let names = find_names(texts.into_iter());
        assert_eq!(names, ["Den Helder", "Ermelo", "Nijkerk", "Putten"]);
    }
}
