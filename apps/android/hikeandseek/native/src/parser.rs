/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Reads the checkpoints from the rows of a sheet and repairs small mistakes with their numbering

use std::collections::{BTreeSet, HashMap};

use serde::{Deserialize, Serialize};

use crate::coords::to_digit;
use crate::layout::{Cell, Row, find_rows};
use crate::towns;
use crate::words::correct_words;

#[derive(Default, Serialize)]
pub(crate) struct Sheet {
    /// The names of towns in the text
    pub(crate) towns: Vec<String>,
    pub(crate) points: Vec<Point>,
}

impl Sheet {
    pub(crate) fn count_certain(&self) -> usize {
        self.points.iter().filter(|point| !point.uncertain).count()
    }
}

/// A checkpoint as printed on the sheet, with its coordinates in one of the notations of `coords`
#[derive(Clone, Default, Serialize, Deserialize)]
pub(crate) struct Point {
    pub(crate) id: String,
    pub(crate) x: String,
    pub(crate) y: String,
    #[serde(default)]
    pub(crate) description: String,
    /// The id could not be read and is a guess
    #[serde(default)]
    pub(crate) uncertain: bool,
}

// MARK: Ids
/// A word before fewer different ids than this is a part of a description
const MIN_NAMED_IDS: usize = 4;

/// The groups of checkpoints on a sheet: `12`, `B` and `S3`
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Group {
    Number,
    Letter,
    Prefix(char),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Id {
    pub(crate) group: Group,
    pub(crate) number: u32,
}

impl Id {
    pub(crate) fn parse(text: &str) -> Option<Self> {
        // Some sheets have a mark after an id, like a star
        let text = text.trim_matches(|char: char| !char.is_alphanumeric());
        let text = text.to_ascii_uppercase();
        let first = text.chars().next()?;
        let (group, number) = if first.is_ascii_digit() {
            (Group::Number, text.parse().ok()?)
        } else if !first.is_ascii_uppercase() {
            return None;
        } else if text.len() == 1 {
            (Group::Letter, u32::from(first) - u32::from('A') + 1)
        } else {
            (Group::Prefix(first), text[1..].parse().ok()?)
        };
        (number > 0).then_some(Self { group, number })
    }

    const fn with_group(self, group: Group) -> Self {
        Self {
            group,
            number: self.number,
        }
    }

    pub(crate) const fn with_number(self, number: u32) -> Self {
        Self {
            group: self.group,
            number,
        }
    }
}

impl std::fmt::Display for Id {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.group {
            Group::Number => write!(f, "{}", self.number),
            Group::Letter => match char::from_u32(u32::from('A') + self.number - 1) {
                Some(letter) => write!(f, "{letter}"),
                None => write!(f, "?"),
            },
            Group::Prefix(prefix) => write!(f, "{prefix}{}", self.number),
        }
    }
}

// MARK: Rows
#[derive(Clone)]
struct Entry {
    line: usize,
    id: Option<Id>,
    x: String,
    y: String,
    description: String,
}

// The id in a word with marks around it, or stuck to the word after it like `63Bank`
fn split_id(text: &str) -> Option<(Id, &str)> {
    let end = text.find(char::is_whitespace).unwrap_or(text.len());
    let (word, rest) = text.split_at(end);
    let clean = word.trim_matches(|char: char| ":;.,?*'\"()".contains(char));
    if clean.chars().all(char::is_alphanumeric)
        && let Some(id) = Id::parse(clean)
        && clean.len() <= 3
    {
        return Some((id, rest));
    }
    let digits = text.chars().take_while(char::is_ascii_digit).count();
    let next = text[digits..].chars().next()?;
    if (1..=2).contains(&digits) && next.is_uppercase() {
        return Some((Id::parse(&text[..digits])?, &text[digits..]));
    }
    None
}

// The number after a short name like `CP09`, in which the 0 is easily read as an O
fn read_named_number(word: &str) -> Option<Id> {
    let digits = word.get(2..)?;
    let is_name = word[..2].bytes().all(|byte| byte.is_ascii_uppercase());
    if !is_name || digits.len() > 3 || !digits.contains(|char: char| char.is_ascii_digit()) {
        return None;
    }
    let digits = digits
        .chars()
        .map(|char| to_digit(char).map(|(digit, _)| digit))
        .collect::<Option<String>>()?;
    Id::parse(&digits)
}

// The names that are used before the ids on this sheet, like `halte` for `Halte 1` and `Halte 2`
fn learn_names(cells: &[Cell]) -> BTreeSet<String> {
    let mut names = HashMap::<String, BTreeSet<String>>::new();
    for cell in cells {
        let mut words = cell.text.split_whitespace();
        if let (Some(name), Some(word)) = (words.next(), words.next())
            && name.len() > 1
            && name.chars().all(char::is_alphabetic)
            && let Some((id, _)) = split_id(word)
        {
            let ids = names.entry(name.to_lowercase()).or_default();
            ids.insert(id.to_string());
        }
    }
    names.retain(|_, ids| ids.len() >= MIN_NAMED_IDS);
    names.into_keys().collect()
}

/// Split a text in its id and the rest, an id can have a name before it like `Post A`
fn read_id<'a>(text: &'a str, names: &BTreeSet<String>) -> (Option<Id>, &'a str) {
    let text = text.trim_start_matches(|char: char| !char.is_alphanumeric());
    let named = |name: &str| {
        let name = name.to_lowercase();
        ["nr", "nr.", "no", "no."].contains(&name.as_str())
            || names.contains(&name)
            || ["post", "point", "punt", "nummer"]
                .iter()
                .any(|part| name.contains(part))
    };
    if let Some((name, rest)) = text.split_once(' ')
        && named(name)
    {
        // The id behind a name can't be another word, so all looking alike letters are allowed
        let rest = rest.trim_start();
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let word = rest[..end].replace('$', "S");
        return match split_id(&word) {
            Some((id, stuck)) => (Some(id), &rest[end - stuck.len()..]),
            None => (None, rest),
        };
    }
    // Something next to the paper that is read as a letter before the number
    if let Some((noise, rest)) = text.split_once(' ')
        && noise.len() == 1
        && noise.bytes().all(|byte| byte.is_ascii_uppercase())
        && let Some((id, rest)) = split_id(rest)
        && id.group == Group::Number
    {
        return (Some(id), rest);
    }
    let end = text.find(char::is_whitespace).unwrap_or(text.len());
    let word = text[..end].trim_end_matches([':', ';', '.', ',', '*', ')']);
    if let Some(id) = read_named_number(word) {
        return (Some(id), &text[end..]);
    }
    match split_id(text) {
        // A single letter is only an id with a mark after it or when nothing follows, else it is the
        // start of a sentence
        Some((id, rest))
            if id.group != Group::Letter || rest.trim().is_empty() || word.len() < end =>
        {
            (Some(id), rest)
        }
        _ => (None, text),
    }
}

// Things next to the paper are sometimes read as a character in front of the description, but keep
// texts like `2 bomen` and `5e boom`
fn trim_noise(text: &str) -> &str {
    let text = text.trim_start();
    let Some((word, rest)) = text.split_once(' ') else {
        return text;
    };
    let noise = match word.as_bytes() {
        [letter] => letter.is_ascii_uppercase(),
        [digit, letter] => {
            digit.is_ascii_digit() && letter.is_ascii_alphabetic() && *letter != b'e'
        }
        _ => false,
    };
    if noise { rest } else { text }
}

fn read_entry(row: &Row, names: &BTreeSet<String>) -> Option<Entry> {
    let (id, description) = read_id(&row.before, names);
    // Other text with a long number, like a phone number
    if id.is_none() && !row.before.is_empty() && row.after.is_empty() && description.len() > 60 {
        return None;
    }
    let trim = |text: &str| {
        text.trim_start_matches(|char: char| char.is_whitespace() || ":;.,?!*-".contains(char))
            .trim_end()
            .to_string()
    };
    let description = [trim_noise(description), &row.after, &row.more]
        .map(trim)
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    Some(Entry {
        line: row.line,
        id,
        x: row.x.clone(),
        y: row.y.clone(),
        description,
    })
}

// The ids of entries in this order and if those are certain, and how many are not repaired
fn read_ids(entries: &[Entry]) -> (Vec<(Option<Id>, bool)>, usize) {
    let mut ids = repair_ids(&entries.iter().map(|entry| entry.id).collect::<Vec<_>>());
    let same = entries.iter().zip(&ids);
    let same =
        same.filter(|(entry, (id, certain))| *certain && entry.id.is_some() && entry.id == *id);
    let count = same.count();
    restore_prefixes(&mut ids);
    (ids, count)
}

/// Read the checkpoints from the texts of a sheet, in the order of the numbering
pub(crate) fn parse(cells: &[Cell]) -> Sheet {
    let names = learn_names(cells);
    let mut entries = find_rows(cells, |text| {
        let (id, rest) = read_id(text, &names);
        id.map(|_| rest)
    })
    .iter()
    .filter_map(|row| read_entry(row, &names))
    .collect::<Vec<_>>();
    // The numbering goes down in every column, or on every line to the right
    let mut by_line = entries.clone();
    by_line.sort_by_key(|entry| entry.line);
    let has_columns = !entries.is_sorted_by_key(|entry| entry.line);
    let (mut ids, count) = read_ids(&entries);
    let (ids_by_line, count_by_line) = read_ids(&by_line);
    // Ids that are not read are a guess when both directions are almost as likely
    let is_unclear = count.min(count_by_line) * 4 > count.max(count_by_line) * 3;
    if count_by_line > count {
        (entries, ids) = (by_line, ids_by_line);
    }
    for (entry, (id, certain)) in entries.iter().zip(&mut ids) {
        *certain &= !is_unclear || !has_columns || entry.id == *id;
    }
    Sheet {
        towns: towns::find_names(cells.iter().map(|cell| cell.text.as_str())),
        points: entries
            .into_iter()
            .zip(ids)
            .map(|(entry, (id, certain))| Point {
                id: id.map_or_else(|| "?".to_string(), |id| id.to_string()),
                x: entry.x,
                y: entry.y,
                description: correct_words(&entry.description),
                uncertain: !certain,
            })
            .collect(),
    }
}

// MARK: Numbering
// How well an id fits after an earlier one, none when both can't be right
fn follows(ids: &[Option<Id>], previous: usize, next: usize) -> Option<f32> {
    let (a, b) = (ids[previous]?, ids[next]?);
    if a.group != b.group {
        return Some(-1.2);
    }
    let lines = (next - previous) as u32;
    let difference = b.number.checked_sub(a.number)?;
    if difference < lines {
        return None;
    }
    let skipped = difference - lines;
    Some(if skipped == 0 {
        0.5
    } else {
        -0.1 * skipped as f32
    })
}

// A letter is easily read as a digit, like S1 as 51, and a prefix can be missing
fn looks_like(read: Id, id: Id) -> bool {
    let shape = |id: Id| {
        id.to_string()
            .chars()
            .map(|char| to_digit(char).map_or(char, |(digit, _)| digit))
            .collect::<String>()
    };
    shape(read) == shape(id)
        || (matches!(id.group, Group::Prefix(_)) && read == id.with_group(Group::Number))
}

/// Checkpoints are numbered in order, so find the longest row of ids that fit together and repair
/// the others with it. Returns the ids and if they are certain.
fn repair_ids(ids: &[Option<Id>]) -> Vec<(Option<Id>, bool)> {
    // The best row that ends at each id, as score and previous id
    let mut rows: Vec<(f32, Option<usize>)> = Vec::new();
    for next in 0..ids.len() {
        let score = if ids[next].is_some() { 1.0 } else { -1.0 };
        let best = (0..next)
            .filter_map(|previous| {
                Some((
                    rows[previous].0 + score + follows(ids, previous, next)?,
                    Some(previous),
                ))
            })
            .max_by(|(a, _), (b, _)| a.total_cmp(b))
            .filter(|(best, _)| *best > score);
        rows.push(best.unwrap_or((score, None)));
    }
    let mut row = Vec::new();
    let mut last = (0..ids.len())
        .filter(|&index| ids[index].is_some())
        .max_by(|&a, &b| rows[a].0.total_cmp(&rows[b].0));
    while let Some(index) = last {
        row.push(index);
        last = rows[index].1;
    }
    row.reverse();

    (0..ids.len())
        .map(|index| {
            if row.binary_search(&index).is_ok() {
                return (ids[index], true);
            }
            let after = row.partition_point(|&other| other < index);
            let known = |position: usize| row.get(position).and_then(|&at| Some((at, ids[at]?)));
            let previous = after.checked_sub(1).and_then(known);
            let next = known(after);
            let forward = previous.map(|(at, id)| id.with_number(id.number + (index - at) as u32));
            let backward = next.and_then(|(at, id)| {
                let number = id.number.checked_sub((at - index) as u32)?;
                (number > 0).then(|| id.with_number(number))
            });
            let similar = |id: &Id| ids[index].is_some_and(|read| looks_like(read, *id));
            let expected = match (forward, backward) {
                (Some(forward), Some(backward)) if forward.group == backward.group => {
                    // Both are the same when no line in between is missing
                    [forward, backward]
                        .into_iter()
                        .find(similar)
                        .or_else(|| (forward == backward).then_some(forward))
                }
                // Only the closest line to a known id is certain, except when the sheet starts at 1
                (None, Some(backward)) => {
                    let is_close = next.is_some_and(|(at, _)| at == index + 1);
                    let is_certain = is_close || backward.number == index as u32 + 1;
                    return (Some(backward), is_certain || similar(&backward));
                }
                (_, Some(backward)) => Some(backward),
                // The next group starts at 1 right after this, so this is the end of the previous
                (Some(forward), _) if next.is_some() => {
                    let is_close = previous.is_some_and(|(at, _)| at + 1 == index);
                    return (Some(forward), is_close || similar(&forward));
                }
                _ => forward.filter(similar),
            };
            match expected {
                Some(id) => (Some(id), true),
                None => (ids[index].or(forward), false),
            }
        })
        .collect()
}

// When the numbers start again after the letters, those have a prefix like the S in `S1`. That can be
// missing or read as the digit that looks like it.
fn restore_prefixes(ids: &mut [(Option<Id>, bool)]) {
    let Some(letter) = ids
        .iter()
        .rposition(|(id, certain)| *certain && id.is_some_and(|id| id.group == Group::Letter))
    else {
        return;
    };
    let (before, after) = ids.split_at_mut(letter + 1);
    let is_used = |id: Id| before.iter().any(|(other, _)| *other == Some(id));
    let prefix = after
        .iter()
        .filter_map(|(id, _)| id.map(|id| id.group))
        .find(|group| matches!(group, Group::Prefix(_)));
    // All start with the digit that looks like a letter, like 51, 52 and 53
    let lookalike = ['S', 'B', 'G', 'Z'].into_iter().find(|&letter| {
        let digit = to_digit(letter).map_or(letter, |(digit, _)| digit);
        !after.is_empty()
            && after.iter().enumerate().all(|(index, (id, _))| {
                id.is_some_and(|id| {
                    id.group == Group::Number && id.to_string() == format!("{digit}{}", index + 1)
                })
            })
    });
    for (index, (id, certain)) in after.iter_mut().enumerate() {
        let Some(read) = id.filter(|id| id.group == Group::Number) else {
            continue;
        };
        if let Some(letter) = lookalike {
            *id = Some(Id {
                group: Group::Prefix(letter),
                number: index as u32 + 1,
            });
            *certain = false;
        } else if is_used(read) {
            match prefix {
                Some(prefix) => *id = Some(read.with_group(prefix)),
                None => *certain = false,
            }
        }
    }
}

// MARK: Voting
/// Combine the sheets of the same photo in different sizes, the most common coordinates win.
/// Checkpoints that are not the same in all sizes become uncertain.
pub(crate) fn merge(mut sheets: Vec<Sheet>) -> Sheet {
    let same_place = |a: &Point, b: &Point| a.x == b.x && a.y == b.y;
    let same_id = |a: &Point, b: &Point| a.id == b.id && (a.id != "?" || same_place(a, b));
    // In one size the coordinates can look like another notation, so use the most common one
    let kind = |point: &Point| {
        let is_rd = point.x.bytes().all(|byte| byte.is_ascii_digit());
        is_rd.then_some(point.x.len())
    };
    let mut kinds = HashMap::new();
    for point in sheets.iter().flat_map(|sheet| &sheet.points) {
        *kinds.entry(kind(point)).or_insert(0) += if point.uncertain { 1 } else { 2 };
    }
    if let Some((&common, _)) = kinds.iter().max_by_key(|&(kind, count)| (count, kind)) {
        for sheet in &mut sheets {
            sheet.points.retain(|point| kind(point) == common);
        }
    }

    let Some(best) = (0..sheets.len())
        .rev()
        .max_by_key(|&index| sheets[index].count_certain())
    else {
        return Sheet::default();
    };
    let mut sheet = sheets.swap_remove(best);

    // Add the checkpoints that were only found in another size after the one before it
    for other in &sheets {
        for (index, point) in other.points.iter().enumerate() {
            let known = sheet
                .points
                .iter()
                .any(|known| same_id(known, point) || same_place(known, point));
            if known || point.uncertain {
                continue;
            }
            let position = other.points[..index].last().map_or(Some(0), |previous| {
                let found = sheet
                    .points
                    .iter()
                    .position(|known| same_id(known, previous));
                found.map(|position| position + 1)
            });
            let position = position.unwrap_or(sheet.points.len());
            sheet.points.insert(
                position,
                Point {
                    uncertain: true,
                    ..point.clone()
                },
            );
        }
    }

    for point in &mut sheet.points {
        // A prefix that is read as a digit in this size but not in another one, like S1 as 51
        if let Some(id) = Id::parse(&point.id).filter(|id| id.group == Group::Number)
            && let Some(prefixed) = sheets
                .iter()
                .flat_map(|sheet| &sheet.points)
                .filter(|other| same_place(other, point))
                .find(|other| {
                    Id::parse(&other.id).is_some_and(|other| {
                        matches!(other.group, Group::Prefix(_)) && looks_like(id, other)
                    })
                })
        {
            point.id.clone_from(&prefixed.id);
            point.uncertain = true;
        }
        let others = sheets
            .iter()
            .filter_map(|sheet| sheet.points.iter().find(|other| same_id(other, point)))
            .collect::<Vec<_>>();
        let votes = |x: &str, y: &str| {
            let same = others.iter().filter(|other| other.x == x && other.y == y);
            same.count() + usize::from(point.x == x && point.y == y)
        };
        let winner = others
            .iter()
            .map(|other| (other.x.clone(), other.y.clone()))
            .find(|(x, y)| votes(x, y) * 2 > others.len() + 1);
        point.uncertain |= votes(&point.x, &point.y) <= sheets.len();
        if let Some(winner) = winner {
            (point.x, point.y) = winner;
        }
        // The first digit of a complete x is sometimes cut off, but never added
        if let Some(other) = others.iter().find(|other| {
            let is_cut = point.x.len() == 6 && point.x.starts_with('0');
            is_cut && other.x != point.x && other.x.ends_with(&point.x[1..]) && other.y == point.y
        }) {
            point.x.clone_from(&other.x);
            point.uncertain = true;
        }
        // The description that looks the most like the others has the least mistakes
        let descriptions = std::iter::once(&point.description)
            .chain(others.iter().map(|other| &other.description))
            .collect::<Vec<_>>();
        let difference = |text: &str| -> usize {
            descriptions
                .iter()
                .map(|other| edit_distance(text, other))
                .sum()
        };
        if let Some(best) = descriptions.iter().min_by_key(|text| difference(text)) {
            point.description = (*best).clone();
        }
    }
    mark_cut(&mut sheet.points);
    let towns = sheets.into_iter().flat_map(|sheet| sheet.towns);
    let towns = towns
        .chain(std::mem::take(&mut sheet.towns))
        .collect::<BTreeSet<_>>();
    sheet.towns = towns.into_iter().collect();
    sheet
}

// Mark complete coordinates that are shorter than most others, or miss the first digit of the x
fn mark_cut(points: &mut [Point]) {
    let shape = |point: &Point| {
        let is_cut = point.x.len() == 6 && point.x.starts_with('0');
        (point.x.len(), point.y.len(), is_cut)
    };
    let shapes = points.iter().map(shape).collect::<Vec<_>>();
    for (point, shape) in points.iter_mut().zip(&shapes) {
        let same = shapes.iter().filter(|other| *other == shape).count();
        point.uncertain |= same * 4 < shapes.len();
    }
}

// The number of characters that are different between two texts
fn edit_distance(a: &str, b: &str) -> usize {
    let b = b.chars().collect::<Vec<_>>();
    let mut row = (0..=b.len()).collect::<Vec<_>>();
    for (i, char) in a.chars().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, other) in b.iter().enumerate() {
            let cost = diagonal + usize::from(char != *other);
            diagonal = row[j + 1];
            row[j + 1] = cost.min(diagonal + 1).min(row[j] + 1);
        }
    }
    row[b.len()]
}

// MARK: Sides
/// Add the checkpoints of another side of the same sheet, or of a second photo of the same side
pub(crate) fn combine(mut points: Vec<Point>, added: Vec<Point>) -> Vec<Point> {
    for point in added {
        let same_id = |known: &&mut Point| {
            Id::parse(&point.id).is_some_and(|id| Id::parse(&known.id) == Some(id))
        };
        match points.iter_mut().find(same_id) {
            // The clearest photo wins
            Some(known) if known.uncertain => *known = point,
            Some(known) if point.uncertain || (known.x == point.x && known.y == point.y) => {}
            // Keep both when the same id is used for different places, those get a warning
            _ => points.push(point),
        }
    }
    points.sort_by_key(|point| match Id::parse(&point.id) {
        Some(Id { group, number }) => match group {
            Group::Number => (0, ' ', number),
            Group::Letter => (1, ' ', number),
            Group::Prefix(prefix) => (2, prefix, number),
        },
        None => (3, ' ', 0),
    });
    points
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repaired(ids: &[&str]) -> Vec<String> {
        repair_ids(&ids.iter().map(|id| Id::parse(id)).collect::<Vec<_>>())
            .iter()
            .map(|(id, certain)| {
                format!(
                    "{}{}",
                    id.map_or_else(String::new, |id| id.to_string()),
                    if *certain { "" } else { "?" }
                )
            })
            .collect()
    }

    #[test]
    fn test_repair_ids() {
        assert_eq!(
            repaired(&["", "2", "3", "1", "", "6"]),
            ["1", "2", "3", "4", "5", "6"]
        );
        assert_eq!(repaired(&["7", "B", "9", "10"]), ["7", "8", "9", "10"]);
        assert_eq!(repaired(&["98", "99", "100"]), ["98", "99", "100"]);
        // Two lines were not found
        assert_eq!(repaired(&["1", "2", "5", "6"]), ["1", "2", "5", "6"]);
        // One was not found and one has no id
        assert_eq!(
            repaired(&["1", "2", "", "5", "6"]),
            ["1", "2", "3?", "5", "6"]
        );
        assert_eq!(
            repaired(&["89", "90", "A", "B", "", "D", "51", "S2", "S3"]),
            ["89", "90", "A", "B", "C", "D", "S1", "S2", "S3"]
        );
        assert_eq!(
            repaired(&["A", "B", "C", "0", "S1", "S2", "3", "S4", "510"]),
            ["A", "B", "C", "D", "S1", "S2", "S3", "S4", "510?"]
        );
    }

    #[test]
    fn test_restore_prefixes() {
        let mut ids = ["1", "2", "3", "A", "B", "1", "P2"].map(|id| (Id::parse(id), true));
        restore_prefixes(&mut ids);
        let ids = ids.map(|(id, _)| id.unwrap().to_string());
        assert_eq!(ids, ["1", "2", "3", "A", "B", "P1", "P2"]);
        // The prefix is not read anywhere
        let mut ids = ["1", "2", "A", "1"].map(|id| (Id::parse(id), true));
        restore_prefixes(&mut ids);
        assert_eq!((ids[3].0, ids[3].1), (Id::parse("1"), false));
        let mut ids = ["49", "50", "A", "51", "52", "53"].map(|id| (Id::parse(id), true));
        restore_prefixes(&mut ids);
        let ids = ids.map(|(id, certain)| format!("{}{certain}", id.unwrap()));
        assert_eq!(
            ids[2..],
            ["Atrue", "S1false", "S2false", "S3false"].map(String::from)
        );
    }

    #[test]
    fn test_merge() {
        let sheet = |points: &[(&str, &str)]| Sheet {
            towns: vec!["Ermelo".to_string()],
            points: points
                .iter()
                .map(|(id, x)| Point {
                    id: id.to_string(),
                    x: x.to_string(),
                    y: "8000".to_string(),
                    ..Default::default()
                })
                .collect(),
        };
        let read = |sheet: Sheet| {
            sheet
                .points
                .into_iter()
                .map(|point| format!("{} {} {}", point.id, point.x, point.uncertain))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            read(merge(vec![
                sheet(&[("1", "4472"), ("2", "4500"), ("4", "4700")]),
                sheet(&[("1", "4422"), ("2", "4500"), ("3", "4600")]),
                sheet(&[("1", "4422"), ("2", "4500"), ("4", "4100")]),
            ])),
            ["1 4422 true", "2 4500 false", "3 4600 true", "4 4700 true"]
        );
        assert!(merge(Vec::new()).points.is_empty());
    }

    #[test]
    fn test_merge_unclear() {
        let sheet = |points: &[(&str, &str, &str)]| Sheet {
            points: points
                .iter()
                .map(|(id, x, y)| Point {
                    id: id.to_string(),
                    x: x.to_string(),
                    y: y.to_string(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        let read = |sheets: Vec<Sheet>| {
            let points = merge(sheets).points.into_iter();
            points
                .map(|point| format!("{} {} {}", point.id, point.x, point.uncertain))
                .collect::<Vec<_>>()
        };
        // Different checkpoints without an id stay different
        let unknown = || sheet(&[("?", "4422", "8219"), ("?", "4500", "8100")]);
        let points = read(vec![unknown(), unknown()]);
        assert_eq!(points, ["? 4422 false", "? 4500 false"]);
        // The first digit is cut off in one size
        let points = read(vec![
            sheet(&[("1", "158734", "435192")]),
            sheet(&[("1", "058734", "435192")]),
        ]);
        assert_eq!(points, ["1 158734 true"]);
        // One size that looks like another notation
        let points = read(vec![
            sheet(&[("1", "188", "674"), ("2", "322", "067")]),
            sheet(&[("1", "188674", "322067")]),
            sheet(&[("1", "188674", "322067")]),
            sheet(&[("1", "188674", "322067")]),
        ]);
        assert_eq!(points, ["1 188674 true"]);
        // An S that is read as a 5
        let points = read(vec![
            sheet(&[("S1", "4422", "8219")]),
            sheet(&[("51", "4422", "8219")]),
        ]);
        assert_eq!(points, ["S1 4422 true"]);
    }

    #[test]
    fn test_combine() {
        let points = |points: &[(&str, &str, bool)]| {
            points
                .iter()
                .map(|&(id, x, uncertain)| Point {
                    id: id.to_string(),
                    x: x.to_string(),
                    y: "8000".to_string(),
                    uncertain,
                    ..Default::default()
                })
                .collect::<Vec<_>>()
        };
        let combined = combine(
            points(&[
                ("4", "4400", true),
                ("5*", "4500", false),
                ("S1", "4900", false),
            ]),
            points(&[
                ("1", "4100", false),
                ("4", "4401", false),
                ("5", "4500", false),
                ("A", "4800", false),
                ("S1", "4901", false),
            ]),
        );
        let combined = combined
            .iter()
            .map(|point| format!("{} {}", point.id, point.x))
            .collect::<Vec<_>>();
        assert_eq!(
            combined,
            [
                "1 4100", "4 4401", "5* 4500", "A 4800", "S1 4900", "S1 4901"
            ]
        );
    }

    #[test]
    fn test_read_id() {
        for (text, id, rest) in [
            ("58 Bankje", "58", " Bankje"),
            ("17*:", "17", ""),
            ("23?:", "23", ""),
            ("63Prullenbak speeltuin", "63", "Prullenbak speeltuin"),
            ("Supercheckpoint S1 In het hutje", "S1", " In het hutje"),
            ("Supercheckpoint $10", "S10", ""),
            ("Post 63Bank speeltuin", "63", "Bank speeltuin"),
            ("Slaappost A Trainveld", "A", " Trainveld"),
            ("A) Achter hek", "A", " Achter hek"),
            ("O 58 Bankje", "58", " Bankje"),
            ("A Achter hek", "", "A Achter hek"),
            ("Nr. 12 Hek", "12", " Hek"),
            ("CPO9: Hek", "9", " Hek"),
            ("WP12* Hek", "12", " Hek"),
            ("Boom bij poort", "", "Boom bij poort"),
            ("5e boom", "", "5e boom"),
        ] {
            let (actual, actual_rest) = read_id(text, &BTreeSet::new());
            assert_eq!(
                actual.map_or_else(String::new, |id| id.to_string()),
                id,
                "{text}"
            );
            assert_eq!(actual_rest, rest, "{text}");
        }
    }

    #[test]
    fn test_learn_names() {
        let cell = |text: String, y: f32| Cell {
            text,
            start: (0.0, y),
            end: (400.0, y),
            height: 20.0,
        };
        let cells = (1..=5)
            .map(|id| {
                cell(
                    format!("Halte {id}: 442{id} 8219 Boom {}", id % 2),
                    id as f32 * 40.0,
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(learn_names(&cells), BTreeSet::from(["halte".to_string()]));
        let sheet = parse(&cells);
        let ids = sheet.points.iter().map(|point| point.id.as_str());
        assert_eq!(ids.collect::<Vec<_>>(), ["1", "2", "3", "4", "5"]);
        assert_eq!(sheet.points[0].description, "Boom 1");
    }

    #[test]
    fn test_trim_noise() {
        assert_eq!(trim_noise(" D Buitenste berk"), "Buitenste berk");
        assert_eq!(trim_noise("5g Prullenbak"), "Prullenbak");
        for text in ["2 bomen", "5e boom", "Op hek", "Hek"] {
            assert_eq!(trim_noise(text), text);
        }
    }

    #[test]
    fn test_read_line() {
        for (text, expected) in [
            ("16*:4581 8067 Achter bord", "16 4581 8067 Achter bord"),
            ("55?4318 8669: Paal", "55 4318 8669 Paal"),
            ("623940 8760: Dunne boom", "62 3940 8760 Dunne boom"),
            ("72?43108870: Berk", "72 4310 8870 Berk"),
            ("S94273 7769: Achter", "S9 4273 7769 Achter"),
            ("8: 4O84 85l4: Paal", "8 4084 8514 Paal"),
            ("12 Paal bij hek 4422 8219", "12 4422 8219 Paal bij hek"),
        ] {
            let cell = Cell {
                text: text.to_string(),
                start: (0.0, 0.0),
                end: (400.0, 0.0),
                height: 20.0,
            };
            let point = &parse(&[cell]).points[0];
            assert_eq!(
                format!("{} {} {} {}", point.id, point.x, point.y, point.description),
                expected
            );
        }
    }

    #[test]
    fn test_count_digits() {
        for (x, y) in [
            ("442", "821"),
            ("4422", "8219"),
            ("44221", "82194"),
            ("144221", "382194"),
        ] {
            let cell = Cell {
                text: format!("1: {x} {y}: Boom"),
                start: (0.0, 0.0),
                end: (400.0, 0.0),
                height: 20.0,
            };
            let point = &parse(&[cell]).points[0];
            assert_eq!((point.x.as_str(), point.y.as_str()), (x, y));
        }
    }

    // The cells that ocrs found in the photo of a sheet, in which all coordinates are right
    fn read_cells(tsv: &str) -> Vec<Cell> {
        tsv.lines()
            .map(|line| {
                let fields = line.splitn(6, '\t').collect::<Vec<_>>();
                let number = |index: usize| fields[index].parse().unwrap();
                Cell {
                    start: (number(0), number(1)),
                    end: (number(2), number(3)),
                    height: number(4),
                    text: fields[5].to_string(),
                }
            })
            .collect()
    }

    fn assert_points(sheet: &Sheet, ids: &[String], expected: &[&str]) {
        let actual = sheet.points.iter().map(|point| point.id.as_str());
        assert_eq!(actual.collect::<Vec<_>>(), ids);
        assert!(sheet.points.iter().all(|point| !point.uncertain));
        let points = sheet
            .points
            .iter()
            .map(|point| format!("{} {} {} {}", point.id, point.x, point.y, point.description))
            .collect::<Vec<_>>();
        for expected in expected {
            assert!(points.iter().any(|point| point == expected), "{expected}");
        }
    }

    fn ids(prefix: &str, numbers: std::ops::RangeInclusive<usize>) -> Vec<String> {
        numbers.map(|number| format!("{prefix}{number}")).collect()
    }

    fn letters(letters: &str) -> Vec<String> {
        letters.chars().map(String::from).collect()
    }

    // A list in two columns, with the coordinates before the description
    #[test]
    fn test_2025() {
        let cells = read_cells(include_str!("testdata/2025.tsv"));
        let ids = [ids("", 1..=90), letters("ABCD"), ids("S", 1..=10)].concat();
        for angle in [-0.2_f32, 0.0, 0.2] {
            let (sin, cos) = angle.sin_cos();
            let mut cells = cells.clone();
            for cell in &mut cells {
                for (x, y) in [&mut cell.start, &mut cell.end] {
                    (*x, *y) = (*x * cos - *y * sin, *x * sin + *y * cos);
                }
            }
            assert_points(
                &parse(&cells),
                &ids,
                &[
                    "1 4422 8219 Linker boom bij slagboom",
                    "4 4683 8174 Afgebroken boom",
                    "S6 4301 8991 Fietspaal",
                ],
            );
        }
    }

    // A table on both sides of a curled paper, with the coordinates after the description
    #[test]
    fn test_2026() {
        let front = parse(&read_cells(include_str!("testdata/2026-front.tsv")));
        assert_points(
            &front,
            &ids("", 1..=57),
            &[
                "1 6453 7788 Buitenste berk",
                "17 6109 7090 Paaltje naast fietspad en soms twee eenden",
                "56 7209 7431 Afgebroken boom",
            ],
        );
        let back = parse(&read_cells(include_str!("testdata/2026-back.tsv")));
        let back_ids = [ids("", 58..=90), ids("S", 1..=10), letters("ABCD")].concat();
        assert_points(
            &back,
            &back_ids,
            &[
                "63 7032 7420 Prullenbak speeltuin",
                "S6 6437 7954 Super Boom",
                "D 6893 8105 Welterusten",
            ],
        );
        for town in ["Ermelo", "Nijkerk", "Putten"] {
            assert!(back.towns.iter().any(|name| name == town), "{town}");
        }
        let points = combine(front.points, back.points);
        let all = [ids("", 1..=90), letters("ABCD"), ids("S", 1..=10)].concat();
        assert_eq!(
            points.iter().map(|point| &point.id).collect::<Vec<_>>(),
            all.iter().collect::<Vec<_>>()
        );
    }

    #[test]
    fn test_empty() {
        assert!(parse(&[]).points.is_empty());
    }
}
