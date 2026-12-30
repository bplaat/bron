/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Finds the rows and columns of a sheet, which can be tilted, curled and photographed from an angle
//!
//! Every year the sheet looks different: a list or a table, with one or more columns and with the
//! coordinates before or after the description. The coordinates of a sheet are all written in the same
//! way, so all other text is placed around those.

use std::collections::BTreeSet;

use crate::coords::{Notation, is_zone};

/// A piece of recognized text with the centers of its left and right side
#[derive(Clone)]
pub(crate) struct Cell {
    pub(crate) text: String,
    pub(crate) start: (f32, f32),
    pub(crate) end: (f32, f32),
    pub(crate) height: f32,
}

/// A few words can look like a zone by accident
const MIN_ZONES: usize = 10;
/// Parts of a coordinate are closer together than this, in text heights
const MAX_JOIN_GAP: f32 = 2.0;
/// The largest space between the two coordinates of a checkpoint, in text heights
const MAX_CELL_GAP: f32 = 20.0;
/// The largest distance of two coordinates below each other, in text heights
const MAX_LINE_GAP: f32 = 3.0;

/// The texts of a checkpoint around its coordinates
#[derive(Clone, Debug, Default)]
pub(crate) struct Row {
    pub(crate) before: String,
    pub(crate) x: String,
    pub(crate) y: String,
    pub(crate) after: String,
    /// The text on the next lines
    pub(crate) more: String,
    /// The number of the line on the sheet, columns next to each other have the same lines
    pub(crate) line: usize,
}

// MARK: Geometry
fn median(mut values: Vec<f32>) -> f32 {
    values.sort_by(f32::total_cmp);
    values.get(values.len() / 2).copied().unwrap_or_default()
}

// Rotate the cells so that most text is horizontal
fn straighten(cells: &mut [Cell]) {
    let angle = median(
        cells
            .iter()
            .filter(|cell| cell.end.0 - cell.start.0 > cell.height * 5.0)
            .map(|cell| (cell.end.1 - cell.start.1).atan2(cell.end.0 - cell.start.0))
            .collect(),
    );
    let (sin, cos) = (-angle).sin_cos();
    for cell in cells {
        for (x, y) in [&mut cell.start, &mut cell.end] {
            (*x, *y) = (*x * cos - *y * sin, *x * sin + *y * cos);
        }
    }
}

/// The direction of the text, which changes over the sheet when it is curled or not flat in the photo
struct Slope {
    center: (f32, f32),
    // The slope in the center and how much it changes to the right and to the bottom
    terms: [f64; 3],
}

impl Slope {
    // Fit a plane through the slopes of the cells, in which longer cells count more
    fn new(cells: &[Cell], height: f32) -> Self {
        let long = cells
            .iter()
            .filter(|cell| cell.end.0 - cell.start.0 > height * 3.0)
            .collect::<Vec<_>>();
        let center = (
            median(long.iter().map(|cell| cell.start.0).collect()),
            median(long.iter().map(|cell| cell.start.1).collect()),
        );
        let mut slope = Self {
            center,
            terms: [0.0; 3],
        };
        if long.len() < 12 {
            return slope;
        }
        for _ in 0..8 {
            let mut matrix = [[0.0; 4]; 3];
            for cell in &long {
                let length = cell.end.0 - cell.start.0;
                let actual = (cell.end.1 - cell.start.1) / length;
                let middle = (
                    (cell.start.0 + cell.end.0) / 2.0,
                    (cell.start.1 + cell.end.1) / 2.0,
                );
                // Cells with a strange direction count less every time
                let error = (actual - slope.at(middle)) * length / height;
                let weight = f64::from(length / height) / f64::from(1.0 + (error * 4.0).powi(2));
                let row = slope.row(middle);
                for i in 0..3 {
                    for j in 0..3 {
                        matrix[i][j] += weight * row[i] * row[j];
                    }
                    matrix[i][3] += weight * row[i] * f64::from(actual);
                }
            }
            // Prefer no change of the direction without enough text to know it
            let total = matrix[0][0];
            matrix[1][1] += total * 0.02;
            matrix[2][2] += total * 0.02;
            slope.terms = solve(matrix);
        }
        slope
    }

    fn row(&self, point: (f32, f32)) -> [f64; 3] {
        [
            1.0,
            f64::from(point.0 - self.center.0) / 1000.0,
            f64::from(point.1 - self.center.1) / 1000.0,
        ]
    }

    fn at(&self, point: (f32, f32)) -> f32 {
        let row = self.row(point);
        row.iter().zip(self.terms).map(|(a, b)| a * b).sum::<f64>() as f32
    }

    // The height of the row through a point at the center of the sheet
    fn flatten(&self, point: (f32, f32)) -> f32 {
        const STEPS: usize = 16;
        let step = (self.center.0 - point.0) / STEPS as f32;
        let (mut x, mut y) = point;
        for _ in 0..STEPS {
            y += self.at((x + step / 2.0, y)) * step;
            x += step;
        }
        y
    }
}

// Solve three linear equations
fn solve(mut matrix: [[f64; 4]; 3]) -> [f64; 3] {
    for i in 0..3 {
        let pivot = matrix[i][i];
        if pivot.abs() < 1e-12 {
            return [0.0; 3];
        }
        for value in &mut matrix[i] {
            *value /= pivot;
        }
        let row = matrix[i];
        for (j, other) in matrix.iter_mut().enumerate() {
            if i != j {
                let factor = other[i];
                for (value, pivot) in other.iter_mut().zip(row) {
                    *value -= factor * pivot;
                }
            }
        }
    }
    matrix.map(|row| row[3])
}

// MARK: Rows
/// A text of a row with its place from the first line of the row
struct Part {
    line: i32,
    // The distance below the coordinates
    offset: f32,
    left: f32,
    text: String,
}

/// The coordinates of a checkpoint with their place on the flattened sheet
struct Anchor {
    left: f32,
    right: f32,
    y: f32,
    // The start of the text before the coordinates in the same cell
    start: f32,
    // The texts in this row before the coordinates and after it
    before: Vec<Part>,
    after: Vec<Part>,
    more: Vec<String>,
    last_y: f32,
    has_y_first: bool,
    coordinates: (String, String),
}

impl Anchor {
    // Number the lines of the texts, the line of the coordinates is 0. The texts of a line are not
    // exactly at the same height, so a line starts after a space.
    fn number_lines(&mut self, height: f32) {
        let mut parts = self
            .before
            .iter_mut()
            .chain(&mut self.after)
            .collect::<Vec<_>>();
        parts.sort_by(|a, b| a.offset.total_cmp(&b.offset));
        let own = parts.partition_point(|part| part.offset < -height * 0.6);
        let (above, below) = parts.split_at_mut(own);
        let (mut line, mut last) = (0, 0.0);
        for part in below {
            line += i32::from(part.offset - last > height * 0.6);
            last = part.offset;
            part.line = line;
        }
        (line, last) = (-1, f32::NAN);
        for part in above.iter_mut().rev() {
            line -= i32::from(last - part.offset > height * 0.6);
            last = part.offset;
            part.line = line;
        }
    }
}

// The horizontal place of a character in a cell
fn char_x(cell: &Cell, index: usize, length: usize) -> f32 {
    cell.start.0 + (cell.end.0 - cell.start.0) * index as f32 / length.max(1) as f32
}

/// The coordinates in a sheet when all are written in one notation
struct Found {
    anchors: Vec<Anchor>,
    // The cells with coordinates
    used: Vec<bool>,
    score: usize,
}

// Find the coordinates in a cell, in two cells next to each other or in two cells below each other
fn find_anchors(cells: &[Cell], ys: &[f32], notation: Notation, height: f32) -> Found {
    let mut anchors = Vec::new();
    let mut used = vec![false; cells.len()];
    let mut score = 0;
    let texts = cells
        .iter()
        .map(|cell| cell.text.chars().collect::<Vec<_>>())
        .collect::<Vec<_>>();
    // The coordinates are from a character in the first cell up to a character in the last cell
    let mut add = |first: (usize, usize), last: (usize, usize), y: f32, coordinates| {
        let x = |(cell, char): (usize, usize)| char_x(&cells[cell], char, texts[cell].len());
        let part = |left: f32, chars: &[char]| {
            let text = chars.iter().collect::<String>();
            let text = notation.trim_label(&text).trim().to_string();
            (!text.is_empty()).then_some(Part {
                line: 0,
                offset: 0.0,
                left,
                text,
            })
        };
        let start = cells[first.0].start.0;
        anchors.push(Anchor {
            left: x(first),
            right: x(last),
            y,
            start,
            before: part(start, &texts[first.0][..first.1])
                .into_iter()
                .collect(),
            after: part(x(last), &texts[last.0][last.1..])
                .into_iter()
                .collect(),
            more: Vec::new(),
            last_y: y,
            has_y_first: notation
                .has_y_label(&texts[first.0][..first.1].iter().collect::<String>()),
            coordinates,
        });
    };
    for (index, chars) in texts.iter().enumerate() {
        if let Some(found) = notation.find(chars) {
            score += found.score;
            used[index] = true;
            add(
                (index, found.start),
                (index, found.end),
                ys[index],
                (found.x, found.y),
            );
        }
    }
    let firsts = (0..cells.len())
        .filter(|&index| !used[index])
        .filter_map(|index| Some((index, notation.find_last(&texts[index])?)))
        .collect::<Vec<_>>();
    for below in [false, true] {
        for (index, (start, first)) in &firsts {
            let index = *index;
            if used[index] {
                continue;
            }
            let distance = |next: usize| {
                if below {
                    ys[next] - ys[index]
                } else {
                    cells[next].start.0 - cells[index].end.0
                }
            };
            let next = (0..cells.len())
                .filter(|&next| next != index && !used[next])
                .filter(|&next| !Notation::is_between(&texts[next]))
                .filter(|&next| {
                    if below {
                        // The id can be in front of the first number
                        let left = char_x(&cells[index], *start, texts[index].len());
                        (cells[next].start.0 - left).abs() < height * 3.0
                            && (height * 0.8..height * MAX_LINE_GAP).contains(&distance(next))
                    } else {
                        (0.0..height * MAX_CELL_GAP).contains(&distance(next))
                            && (ys[next] - ys[index]).abs() < height * 0.6
                    }
                })
                .min_by(|&a, &b| distance(a).total_cmp(&distance(b)));
            let Some((next, end, coordinates)) = next.and_then(|next| {
                let (end, second) = notation.find_first(first, &texts[next])?;
                Some((next, end, notation.pair(first, &second)?))
            }) else {
                continue;
            };
            // Two numbers below each other can also be of two checkpoints, but then the next one is as
            // close
            let is_column = |&(other, _): &(usize, _)| {
                let line = (ys[other] - ys[index])
                    .abs()
                    .min((ys[other] - ys[next]).abs());
                other != index
                    && other != next
                    && (cells[other].start.0 - cells[index].start.0).abs() < height * 3.0
                    && line < distance(next) * 1.5
            };
            if below && notation.is_partial() && firsts.iter().any(is_column) {
                continue;
            }
            used[index] = true;
            used[next] = true;
            score += notation.weight();
            let y = if below {
                ys[index]
            } else {
                f32::midpoint(ys[index], ys[next])
            };
            add((index, *start), (next, end), y, coordinates);
        }
    }
    // Six digits without a space are one complete number, except when most others have a space
    if notation == Notation::Digits(3) && score * 2 < anchors.len() * notation.weight() {
        anchors.clear();
        used.fill(false);
    }
    Found {
        anchors,
        used,
        score,
    }
}

// Join cells with a small space in between, because long coordinates are easily split in their parts.
// The joined cells stay behind without text.
fn join_cells(cells: &[Cell], ys: &[f32], height: f32) -> Vec<Cell> {
    let mut cells = cells.to_vec();
    let mut order = (0..cells.len()).collect::<Vec<_>>();
    order.sort_by(|&a, &b| cells[b].start.0.total_cmp(&cells[a].start.0));
    for index in order {
        let next = (0..cells.len())
            .filter(|&next| next != index && !cells[next].text.is_empty())
            .filter(|&next| (ys[next] - ys[index]).abs() < height * 0.5)
            .map(|next| (cells[next].start.0 - cells[index].end.0, next))
            .filter(|(gap, _)| (-height * 0.5..height * MAX_JOIN_GAP).contains(gap))
            .min_by(|(a, _), (b, _)| a.total_cmp(b));
        if let Some((_, next)) = next {
            let text = std::mem::take(&mut cells[next].text);
            cells[index].text = format!("{} {text}", cells[index].text);
            cells[index].end = cells[next].end;
        }
    }
    cells
}

// The y is printed before the x when the header of the sheet says so
fn has_y_header(cells: &[Cell], ys: &[f32], height: f32) -> bool {
    let labels = |names: [&str; 3]| {
        cells
            .iter()
            .zip(ys)
            .filter(|(cell, _)| {
                let text = cell.text.to_lowercase();
                let word = text.split(|char: char| !char.is_alphabetic()).next();
                text.len() <= 8 && word.is_some_and(|word| names.contains(&word))
            })
            .map(|(cell, y)| (cell.start.0, *y))
            .collect::<Vec<_>>()
    };
    let (xs, ys) = (labels(["x", "oost", "ooster"]), labels(["y", "v", "noord"]));
    // The closest y of every x
    let first = xs
        .iter()
        .filter_map(|x| {
            ys.iter()
                .map(|y| (y.0 - x.0, y.1 - x.1))
                .filter(|(_, line)| line.abs() < height)
                .map(|(gap, _)| gap)
                .min_by(|a, b| a.abs().total_cmp(&b.abs()))
        })
        .filter(|gap| *gap < 0.0)
        .count();
    first * 2 > xs.len()
}

// Remove the zones of UTM coordinates from the other texts
fn remove_zones(
    cells: &[Cell],
    ys: &[f32],
    height: f32,
    used: &mut [bool],
    anchors: &mut [Anchor],
) {
    for ((cell, y), used) in cells.iter().zip(ys).zip(used) {
        if *used || !is_zone(&cell.text) {
            continue;
        }
        let anchor = anchors.iter_mut().find(|anchor| {
            let gap = anchor.start - cell.end.0;
            (anchor.y - y).abs() < height * 0.6 && gap.abs() < height * MAX_CELL_GAP
        });
        if let Some(anchor) = anchor {
            anchor.start = anchor.start.min(cell.start.0);
            *used = true;
        }
    }
    for anchor in anchors {
        for part in &mut anchor.before {
            let (rest, word) = part.text.rsplit_once(' ').unwrap_or(("", &part.text));
            if is_zone(word) {
                part.text = rest.to_string();
            }
        }
        anchor.before.retain(|part| !part.text.is_empty());
    }
}

// The texts in reading order
fn join_parts(mut parts: Vec<&Part>) -> String {
    parts.sort_by(|a, b| a.line.cmp(&b.line).then(a.left.total_cmp(&b.left)));
    let texts = parts.iter().map(|part| part.text.as_str());
    texts.collect::<Vec<_>>().join(" ")
}

fn has_word(text: &str) -> bool {
    text.chars().filter(|char| char.is_alphabetic()).count() >= 3
}

/// Read the rows of a sheet in reading order, `split_id` returns the rest of a text after its id
pub(crate) fn find_rows(cells: &[Cell], split_id: impl Fn(&str) -> Option<&str>) -> Vec<Row> {
    let is_id = |text: &str| split_id(text).is_some();
    let is_only_id = |text: &str| split_id(text).is_some_and(|rest| rest.trim().is_empty());
    let mut cells = cells.to_vec();
    straighten(&mut cells);
    let height = median(cells.iter().map(|cell| cell.height).collect());
    let slope = Slope::new(&cells, height);
    let ys = cells
        .iter()
        .map(|cell| f32::midpoint(slope.flatten(cell.start), slope.flatten(cell.end)))
        .collect::<Vec<_>>();
    let joined = join_cells(&cells, &ys, height);
    let found = Notation::ALL.map(|notation| {
        let cells = if notation.is_partial() {
            &cells
        } else {
            &joined
        };
        (notation, find_anchors(cells, &ys, notation, height))
    });
    // With zones next to the coordinates those can't be RD, also when the letters are hard to read
    let words = cells.iter().flat_map(|cell| cell.text.split(' '));
    let zones = words.filter(|word| is_zone(word)).collect::<Vec<_>>();
    let best = found
        .into_iter()
        .filter(|(notation, found)| {
            !notation.is_partial() || zones.len() * 2 < found.anchors.len().max(MIN_ZONES)
        })
        .max_by_key(|(_, found)| (found.score, found.anchors.len()));
    let Some((notation, found)) = best else {
        return Vec::new();
    };
    let Found {
        mut anchors,
        mut used,
        ..
    } = found;
    let labeled = anchors.iter().filter(|anchor| anchor.has_y_first).count();
    let has_y_first = labeled * 2 > anchors.len() || has_y_header(&cells, &ys, height);
    if notation.is_partial() && has_y_first {
        for Anchor { coordinates, .. } in &mut anchors {
            std::mem::swap(&mut coordinates.0, &mut coordinates.1);
        }
    }
    if matches!(notation, Notation::Utm | Notation::Mgrs) {
        remove_zones(&cells, &ys, height, &mut used, &mut anchors);
        let east = zones.iter().filter(|zone| zone.starts_with("32")).count();
        if east * 2 > zones.len() {
            for Anchor { coordinates, .. } in &mut anchors {
                coordinates.0 = coordinates.0.replacen("31U", "32U", 1);
            }
        }
    }

    // The coordinates of a column are below each other
    anchors.sort_by(|a, b| a.left.total_cmp(&b.left));
    let mut columns: Vec<Vec<Anchor>> = Vec::new();
    let mut last = f32::NEG_INFINITY;
    for anchor in anchors {
        if anchor.left - last > height * 6.0 {
            columns.push(Vec::new());
        }
        last = anchor.left;
        if let Some(column) = columns.last_mut() {
            column.push(anchor);
        }
    }
    for column in &mut columns {
        column.sort_by(|a, b| a.y.total_cmp(&b.y));
    }
    let pitch = median(
        columns
            .iter()
            .flat_map(|column| column.windows(2).map(|pair| pair[1].y - pair[0].y))
            .collect(),
    )
    .max(height * 0.8);
    let nearest = |column: &[Anchor], y: f32| {
        (0..column.len())
            .min_by(|&a, &b| (column[a].y - y).abs().total_cmp(&(column[b].y - y).abs()))
    };

    // A name before an id, like `Post A1`, is not a description
    let has_description = |text: &str| has_word(split_id(text).unwrap_or(text));
    // The coordinates are last when there are descriptions before those of the first column
    let coordinates_last = columns.first().is_some_and(|column| {
        let described = column.iter().filter(|anchor| {
            anchor.before.iter().any(|part| has_description(&part.text))
                || cells.iter().zip(&ys).zip(&used).any(|((cell, y), used)| {
                    !used
                        && (y - anchor.y).abs() < pitch * 0.5
                        && cell.end.0 <= anchor.left + height
                        && has_description(&cell.text)
                })
        });
        described.count() * 2 > column.len()
    });

    let cells = if notation.is_partial() { cells } else { joined };
    let mut others = cells
        .iter()
        .zip(&ys)
        .zip(used)
        .filter(|((cell, _), used)| !used && !notation.trim_label(&cell.text).trim().is_empty())
        .map(|(cell, _)| cell)
        .collect::<Vec<_>>();
    others.sort_by(|a, b| a.1.total_cmp(b.1));
    // The left side of the ids of every column, when those are below each other
    let id_lefts = (0..columns.len())
        .map(|position| {
            let column = &columns[position];
            let border = position
                .checked_sub(1)
                .map_or(f32::NEG_INFINITY, |previous| {
                    median(
                        columns[previous]
                            .iter()
                            .map(|anchor| anchor.right)
                            .collect(),
                    )
                });
            let lefts = others
                .iter()
                .filter(|(cell, y)| {
                    is_only_id(&cell.text)
                        && cell.start.0 > border
                        && nearest(column, **y).is_some_and(|row| {
                            cell.end.0 < column[row].start + height
                                && (column[row].y - *y).abs() < pitch * 0.5
                        })
                })
                .map(|(cell, _)| cell.start.0)
                .collect::<Vec<_>>();
            let count = |left: f32| {
                let near = lefts
                    .iter()
                    .filter(|other| (*other - left).abs() < height * 2.0);
                near.count()
            };
            // The ids are closer to the coordinates than those of another column
            lefts
                .iter()
                .copied()
                .filter(|&left| count(left) * 2 > column.len())
                .max_by(f32::total_cmp)
        })
        .collect::<Vec<_>>();
    let mut unplaced = Vec::new();
    for (cell, &y) in others {
        let middle = f32::midpoint(cell.start.0, cell.end.0);
        let position = if coordinates_last {
            columns
                .iter()
                .position(|column| nearest(column, y).is_some_and(|row| middle < column[row].left))
        } else {
            // The id can be in its own cell before the coordinates
            let of_id = columns.iter().zip(&id_lefts).position(|(_, left)| {
                left.is_some_and(|left| (cell.start.0 - left).abs() < height * 3.0)
                    && is_only_id(&cell.text)
            });
            of_id.or_else(|| {
                columns.iter().rposition(|column| {
                    nearest(column, y).is_some_and(|row| {
                        let anchor = &column[row];
                        let id_width = if anchor.before.is_empty() {
                            height * 6.0
                        } else {
                            height * 2.0
                        };
                        cell.start.0 > anchor.start - id_width
                    })
                })
            })
        };
        let Some(position) = position else {
            continue;
        };
        let column = &mut columns[position];
        let Some(row) = nearest(column, y) else {
            continue;
        };
        if (column[row].y - y).abs() < pitch * 0.5 {
            let anchor = &mut column[row];
            let part = Part {
                line: 0,
                offset: y - anchor.y,
                left: cell.start.0,
                text: cell.text.clone(),
            };
            if middle < anchor.left {
                anchor.before.push(part);
            } else {
                anchor.after.push(part);
            }
        } else {
            unplaced.push((position, cell, y));
        }
    }

    // A long description continues on the next lines, below the start of a text of its row
    for (position, cell, y) in unplaced {
        if is_id(&cell.text) {
            continue;
        }
        let anchor = columns[position]
            .iter_mut()
            .rev()
            .find(|anchor| anchor.y < y);
        if let Some(anchor) = anchor
            && y - anchor.last_y < pitch * 1.6
            && anchor
                .before
                .iter()
                .chain(&anchor.after)
                .any(|part| (part.left - cell.start.0).abs() < height * 3.0)
        {
            anchor.more.push(cell.text.clone());
            anchor.last_y = y;
        }
    }

    // The id can be on a line above the coordinates, with the description after it
    for anchor in columns.iter_mut().flatten() {
        anchor.number_lines(height);
        let lines = anchor.after.iter().map(|part| part.line);
        for line in lines.filter(|line| *line < 0).collect::<BTreeSet<_>>() {
            let on_line = |part: &Part| part.line == line;
            let first = anchor.before.iter().chain(&anchor.after);
            let first = first.filter(|part| on_line(part)).collect::<Vec<_>>();
            if is_id(&join_parts(first)) {
                let above = anchor.after.extract_if(.., |part| on_line(part));
                anchor.before.extend(above);
            }
        }
    }

    let mut line_ys = columns
        .iter()
        .flatten()
        .map(|anchor| anchor.y)
        .collect::<Vec<_>>();
    line_ys.sort_by(f32::total_cmp);
    line_ys.dedup_by(|y, previous| *y - *previous < height * 0.6);
    columns
        .into_iter()
        .flatten()
        .map(|anchor| Row {
            before: join_parts(anchor.before.iter().collect()),
            x: anchor.coordinates.0,
            y: anchor.coordinates.1,
            after: join_parts(anchor.after.iter().collect()),
            more: anchor.more.join(" "),
            line: line_ys.partition_point(|&y| y <= anchor.y),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell(text: &str, x: f32, y: f32) -> Cell {
        Cell {
            text: text.to_string(),
            start: (x, y),
            end: (x + text.len() as f32 * 8.0, y),
            height: 16.0,
        }
    }

    fn read(cells: &[Cell]) -> Vec<String> {
        find_rows(cells, |_| None)
            .into_iter()
            .map(|row| {
                format!(
                    "{}|{} {}|{}|{}",
                    row.before, row.x, row.y, row.after, row.more
                )
            })
            .collect()
    }

    #[test]
    fn test_table_with_coordinates_last() {
        let mut cells = Vec::new();
        for column in 0..3 {
            for row in 0..5 {
                let (x, y) = (column as f32 * 500.0, row as f32 * 40.0);
                cells.push(cell(&format!("{}", column * 5 + row + 1), x, y));
                cells.push(cell("Paal", x + 60.0, y));
                cells.push(cell("4422", x + 300.0, y));
                cells.push(cell(&format!("82{column}{row}"), x + 360.0, y));
            }
        }
        cells.push(cell("bij water", 60.0, 180.0));
        let rows = read(&cells);
        assert_eq!(rows.len(), 15);
        assert_eq!(rows[0], "1 Paal|4422 8200||");
        assert_eq!(rows[4], "5 Paal|4422 8204||bij water");
        assert_eq!(rows[14], "15 Paal|4422 8224||");
    }

    #[test]
    fn test_table_with_coordinates_first() {
        let mut cells = Vec::new();
        for column in 0..2 {
            for row in 0..5 {
                let (x, y) = (column as f32 * 500.0, row as f32 * 20.0);
                cells.push(cell(&format!("{}", column * 5 + row + 1), x, y));
                cells.push(cell("44221 82190", x + 60.0, y));
                cells.push(cell("Paal", x + 260.0, y));
            }
        }
        let rows = read(&cells);
        assert_eq!(rows.len(), 10);
        assert_eq!(rows[0], "1|44221 82190|Paal|");
        assert_eq!(rows[9], "10|44221 82190|Paal|");
    }

    #[test]
    fn test_empty() {
        assert!(read(&[]).is_empty());
        assert!(read(&[cell("Boom", 0.0, 0.0)]).is_empty());
    }

    fn is_number(text: &str) -> Option<&str> {
        let digits = text.trim_start_matches("Post ");
        let rest = digits.trim_start_matches(|char: char| char.is_ascii_digit());
        (rest.len() < digits.len() && digits.len() - rest.len() < 3).then_some(rest)
    }

    #[test]
    fn test_cards() {
        let mut cells = Vec::new();
        for index in 0..6 {
            let (x, y) = ((index % 3) as f32 * 400.0, (index / 3) as f32 * 200.0);
            cells.push(cell(&format!("Post {}", index + 1), x, y));
            cells.push(cell("X:", x, y + 30.0));
            cells.push(cell(&format!("4422{index}0"), x + 30.0, y + 30.0));
            cells.push(cell(&format!("Y: 38219{index}"), x + 120.0, y + 30.0));
            cells.push(cell("Paal", x, y + 60.0));
        }
        let rows = find_rows(&cells, is_number);
        assert_eq!(rows.len(), 0, "x is not in the Netherlands");
        for cell in &mut cells {
            cell.text = cell.text.replace("4422", "1422");
        }
        let rows = find_rows(&cells, is_number);
        let texts = rows.iter().map(|row| {
            format!(
                "{} {}|{} {}|{}",
                row.line, row.before, row.x, row.y, row.after
            )
        });
        assert_eq!(
            texts.collect::<Vec<_>>(),
            [
                "1 Post 1 Paal|142200 382190|",
                "2 Post 4 Paal|142230 382193|",
                "1 Post 2 Paal|142210 382191|",
                "2 Post 5 Paal|142240 382194|",
                "1 Post 3 Paal|142220 382192|",
                "2 Post 6 Paal|142250 382195|",
            ]
        );
    }

    #[test]
    fn test_coordinates_below_each_other() {
        let mut cells = Vec::new();
        for index in 0..5 {
            let y = index as f32 * 150.0;
            cells.push(cell(&format!("{}", index + 1), 0.0, y));
            cells.push(cell(&format!("442{index}"), 300.0, y));
            cells.push(cell("8219", 300.0, y + 30.0));
        }
        let rows = find_rows(&cells, is_number);
        assert_eq!(rows.len(), 5);
        assert_eq!((rows[4].x.as_str(), rows[4].y.as_str()), ("4424", "8219"));
        assert_eq!(rows[4].before, "5");
    }

    #[test]
    fn test_coordinates_below_each_other_after_id() {
        let mut cells = Vec::new();
        for index in 0..4 {
            let y = index as f32 * 150.0;
            cells.push(cell(
                &format!("Post {} N 53? 11.05{index}'", index + 1),
                0.0,
                y,
            ));
            cells.push(cell("E 006? 35.535'", 70.0, y + 30.0));
        }
        let rows = find_rows(&cells, is_number);
        assert_eq!(rows.len(), 4);
        assert_eq!(
            (rows[3].x.as_str(), rows[3].y.as_str()),
            ("53 11.053", "6 35.535")
        );
        assert_eq!(rows[3].before, "Post 4");
    }

    #[test]
    fn test_y_first() {
        let mut cells = vec![cell("Y", 100.0, 0.0), cell("X", 200.0, 0.0)];
        for index in 1..6 {
            let y = index as f32 * 30.0;
            cells.push(cell("8219", 100.0, y));
            cells.push(cell(&format!("442{index}"), 200.0, y));
        }
        assert_eq!(read(&cells)[0], "|4421 8219||");
        let cells = [cell("1 Y: 8219 X: 4422", 0.0, 0.0)];
        assert_eq!(read(&cells), ["1|4422 8219||"]);
    }

    #[test]
    fn test_utm_zone() {
        // The coordinates are split in parts and the zone is not read well
        let cells = [
            cell("1", 0.0, 0.0),
            cell("3211", 80.0, 0.0),
            cell("328387", 125.0, 0.0),
            cell("5763989", 190.0, 0.0),
            cell("Paal", 400.0, 0.0),
        ];
        assert_eq!(read(&cells), ["1|32U 328387 5763989|Paal|"]);
    }
}
