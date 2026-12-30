/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Recognizes the cells of text in a photo with the ocrs models

use anyhow::{Result, bail};
use ocrs::{ImageSource, OcrEngine, OcrEngineParams};

use crate::layout::Cell;
use crate::parser::{Sheet, merge, parse};

/// A photo with fewer clear checkpoints than this could be taken sideways
const MIN_POINTS: usize = 10;
/// The long side of a photo when searching for the sheet in it
const SEARCH_SIZE: usize = 2048;
/// The heights of the text in pixels in which the sheet is read, a misread digit is almost never
/// the same in all
const TEXT_HEIGHTS: [f32; 5] = [19.5, 17.5, 15.5, 14.5, 13.5];
/// A small text is not enlarged more than this, that doesn't make it more readable
const MAX_ZOOM: f32 = 2.5;
/// Fewer words close together are not a part of the sheet
const MIN_BLOCK_WORDS: usize = 9;
/// A shorter text can be a number that is read as letters
const MIN_DESCRIPTION_LETTERS: usize = 4;
/// Words closer together than this many times their height are in the same cell
const WORD_GAP: f32 = 0.9;

/// A greyscale image without padding between the rows
pub(crate) struct Image {
    pub(crate) luma: Vec<u8>,
    pub(crate) width: usize,
    pub(crate) height: usize,
}

/// A part of an image in pixels
struct Area {
    left: usize,
    top: usize,
    width: usize,
    height: usize,
}

/// The sheet in a photo
struct Found {
    area: Area,
    text_height: f32,
}

/// The cells of the sheet in one size
struct Reading {
    scale: f32,
    cells: Vec<Cell>,
}

impl Reading {
    // The cells with only words in another size. Most of the time goes to recognizing those, but
    // only the numbers have to be read in every size.
    fn descriptions(&self, scale: f32) -> Vec<Cell> {
        let ratio = scale / self.scale;
        let resize = |(x, y): (f32, f32)| (x * ratio, y * ratio);
        self.cells
            .iter()
            .filter(|cell| {
                let letters = cell.text.chars().filter(|char| char.is_alphabetic());
                letters.count() >= MIN_DESCRIPTION_LETTERS
                    && !cell.text.contains(|char: char| char.is_ascii_digit())
            })
            .map(|cell| Cell {
                text: cell.text.clone(),
                start: resize(cell.start),
                end: resize(cell.end),
                height: cell.height * ratio,
            })
            .collect()
    }
}

impl Image {
    const fn area(&self) -> Area {
        Area {
            left: 0,
            top: 0,
            width: self.width,
            height: self.height,
        }
    }

    // Copy a part of the image in another size, a pixel is the average of the pixels that it covers
    // or in between the closest pixels when the image is enlarged
    fn scale(&self, area: &Area, scale: f32) -> Self {
        let size = |length: usize| ((length as f32 * scale) as usize).max(1);
        let (width, height) = (size(area.width), size(area.height));
        let weights = |index: usize, start: usize, length: usize| {
            let radius = (0.5 / scale).max(0.5);
            let center = (index as f32 + 0.5) / scale;
            let first = (center - radius).floor().max(0.0) as usize;
            let last = ((center + radius).ceil() as usize).min(length);
            (first..last.max(first + 1))
                .map(|pixel| {
                    let overlap = (center + radius).min(pixel as f32 + 1.0)
                        - (center - radius).max(pixel as f32);
                    (start + pixel.min(length - 1), overlap.max(0.001))
                })
                .collect::<Vec<_>>()
        };
        let columns = (0..width)
            .map(|x| weights(x, area.left, area.width))
            .collect::<Vec<_>>();
        let mut luma = Vec::with_capacity(width * height);
        for y in 0..height {
            let rows = weights(y, area.top, area.height);
            for columns in &columns {
                let (mut sum, mut total) = (0.0, 0.0);
                for &(row, row_weight) in &rows {
                    for &(column, weight) in columns {
                        let weight = weight * row_weight;
                        sum += f32::from(self.luma[row * self.width + column]) * weight;
                        total += weight;
                    }
                }
                luma.push((sum / total).round() as u8);
            }
        }
        Self {
            luma,
            width,
            height,
        }
    }

    fn rotate_right(&self) -> Self {
        let mut luma = Vec::with_capacity(self.luma.len());
        for x in 0..self.width {
            luma.extend(
                (0..self.height)
                    .rev()
                    .map(|y| self.luma[y * self.width + x]),
            );
        }
        Self {
            luma,
            width: self.height,
            height: self.width,
        }
    }
}

/// The rotated box around a word with the centers of its left and right side
struct Word<Rect> {
    rect: Rect,
    start: (f32, f32),
    end: (f32, f32),
    height: f32,
}

pub(crate) struct Scanner {
    engine: OcrEngine,
}

impl Scanner {
    pub(crate) fn new(detection_model: Vec<u8>, recognition_model: Vec<u8>) -> Result<Self> {
        Ok(Self {
            engine: OcrEngine::new(OcrEngineParams {
                detection_model: Some(rten::Model::load(detection_model)?),
                recognition_model: Some(rten::Model::load(recognition_model)?),
                ..Default::default()
            })?,
        })
    }

    /// The checkpoints in a photo, also when it is taken sideways or upside down
    pub(crate) fn scan(&self, image: Image, is_cancelled: impl Fn() -> bool) -> Result<Sheet> {
        if image.width == 0 || image.height == 0 || image.luma.len() != image.width * image.height {
            bail!("Invalid image size");
        }
        let read = |image: &Image, found: &Found, height: f32, known: Option<&Reading>| {
            if is_cancelled() {
                bail!("Cancelled");
            }
            self.read(image, found, height, known)
        };
        // Rotated digits look like other digits, but their numbering doesn't fit
        let mut image = image;
        let mut best: Option<(Image, Found, Reading, Sheet)> = None;
        for turn in 0..4 {
            let found = self.find_sheet(&image)?;
            let reading = read(&image, &found, TEXT_HEIGHTS[0], None)?;
            let sheet = parse(&reading.cells);
            let certain = sheet.count_certain();
            let upright = certain >= MIN_POINTS && certain * 5 > sheet.points.len() * 4;
            let next = (turn < 3 && !upright).then(|| image.rotate_right());
            if best
                .as_ref()
                .is_none_or(|(_, _, _, best)| certain > best.count_certain())
            {
                best = Some((image, found, reading, sheet));
            }
            match next {
                Some(next) => image = next,
                None => break,
            }
        }
        let Some((image, found, first, sheet)) = best else {
            return Ok(Sheet::default());
        };
        let mut sheets = vec![sheet];
        for height in &TEXT_HEIGHTS[1..] {
            sheets.push(parse(&read(&image, &found, *height, Some(&first))?.cells));
        }
        Ok(merge(sheets))
    }

    // Read the sheet with its text in this height
    fn read(
        &self,
        image: &Image,
        found: &Found,
        height: f32,
        known: Option<&Reading>,
    ) -> Result<Reading> {
        let scale = (height / found.text_height).min(MAX_ZOOM);
        let known = known.map_or_else(Vec::new, |known| known.descriptions(scale));
        Ok(Reading {
            scale,
            cells: self.recognize(&image.scale(&found.area, scale), &known)?,
        })
    }

    // The part of the photo with the text and the height of the text
    fn find_sheet(&self, image: &Image) -> Result<Found> {
        let scale = (SEARCH_SIZE as f32 / image.width.max(image.height) as f32).min(1.0);
        let small = image.scale(&image.area(), scale);
        let input = self.engine.prepare_input(source(&small)?)?;
        let words = self.engine.detect_words(&input)?;
        let words = words
            .iter()
            .map(|rect| to_word(rect.corners().map(|corner| (corner.x, corner.y)), ()))
            .collect::<Vec<_>>();
        let height = median(words.iter().map(|word| word.height));

        // Things in the background can look like a word, but those are not close to a lot of others
        let words = words
            .into_iter()
            .filter(|word| word.height > height * 0.5 && word.height < height * 2.0)
            .collect::<Vec<_>>();
        let words = find_blocks(&words, height)
            .into_iter()
            .filter(|block| block.len() >= MIN_BLOCK_WORDS)
            .flatten()
            .collect::<Vec<_>>();
        if words.is_empty() {
            return Ok(Found {
                area: image.area(),
                text_height: TEXT_HEIGHTS[0],
            });
        }
        let (mut left, mut top, mut right, mut bottom) = (f32::MAX, f32::MAX, 0f32, 0f32);
        for word in words {
            left = left.min(word.start.0);
            right = right.max(word.end.0);
            top = top.min(word.start.1.min(word.end.1));
            bottom = bottom.max(word.start.1.max(word.end.1));
        }
        let margin = height * 3.0;
        let pixel = |value: f32, max: usize| ((value / scale).max(0.0) as usize).min(max);
        let (left, top) = (
            pixel(left - margin, image.width),
            pixel(top - margin, image.height),
        );
        Ok(Found {
            area: Area {
                left,
                top,
                width: pixel(right + margin, image.width) - left,
                height: pixel(bottom + margin, image.height) - top,
            },
            text_height: height / scale,
        })
    }

    /// The text of all cells, words with a small space in between are one cell. The known cells are
    /// not recognized again.
    pub(crate) fn recognize(&self, image: &Image, known: &[Cell]) -> Result<Vec<Cell>> {
        let input = self.engine.prepare_input(source(image)?)?;
        let words = self
            .engine
            .detect_words(&input)?
            .into_iter()
            .map(|rect| to_word(rect.corners().map(|corner| (corner.x, corner.y)), rect))
            .collect();
        let mut cells = Vec::new();
        let mut rects = Vec::new();
        for line in group_words(words) {
            let (Some(first), Some(last)) = (line.first(), line.last()) else {
                continue;
            };
            let mut cell = Cell {
                text: String::new(),
                start: first.start,
                end: last.end,
                height: median(line.iter().map(|word| word.height)),
            };
            if let Some(known) = known.iter().find(|known| is_same_place(known, &cell)) {
                cell.text.clone_from(&known.text);
            } else {
                rects.push(line.iter().map(|word| word.rect).collect::<Vec<_>>());
            }
            cells.push(cell);
        }
        let mut texts = self.engine.recognize_text(&input, &rects)?.into_iter();
        for cell in cells.iter_mut().filter(|cell| cell.text.is_empty()) {
            if let Some(text) = texts.next().flatten() {
                cell.text = text.to_string().trim().to_string();
            }
        }
        cells.retain(|cell| !cell.text.is_empty());
        Ok(cells)
    }
}

fn is_same_place(a: &Cell, b: &Cell) -> bool {
    let is_near = |a: (f32, f32), b_point: (f32, f32)| {
        (a.0 - b_point.0).abs() < b.height * 0.8 && (a.1 - b_point.1).abs() < b.height * 0.5
    };
    is_near(a.start, b.start) && is_near(a.end, b.end)
}

fn source(image: &Image) -> Result<ImageSource<'_>> {
    Ok(ImageSource::from_bytes(
        &image.luma,
        (image.width as u32, image.height as u32),
    )?)
}

fn median(values: impl Iterator<Item = f32>) -> f32 {
    let mut values = values.collect::<Vec<_>>();
    values.sort_by(f32::total_cmp);
    values.get(values.len() / 2).copied().unwrap_or(1.0)
}

fn to_word<Rect>(mut corners: [(f32, f32); 4], rect: Rect) -> Word<Rect> {
    corners.sort_by(|a, b| a.0.total_cmp(&b.0));
    let middle = |a: (f32, f32), b: (f32, f32)| ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
    Word {
        rect,
        start: middle(corners[0], corners[1]),
        end: middle(corners[2], corners[3]),
        height: (corners[0].0 - corners[1].0).hypot(corners[0].1 - corners[1].1),
    }
}

// Group the words that are close to each other, also over the space between two columns
fn find_blocks<Rect>(words: &[Word<Rect>], height: f32) -> Vec<Vec<&Word<Rect>>> {
    let is_near = |a: &Word<Rect>, b: &Word<Rect>| {
        let gap = (a.start.0 - b.end.0).max(b.start.0 - a.end.0);
        gap < height * 20.0 && (a.start.1 - b.start.1).abs() < height * 12.0
    };
    let mut left = words.iter().collect::<Vec<_>>();
    let mut blocks = Vec::new();
    while let Some(word) = left.pop() {
        let mut block = vec![word];
        let mut index = 0;
        while index < block.len() {
            let word = block[index];
            block.extend(left.extract_if(.., |other| is_near(word, other)));
            index += 1;
        }
        blocks.push(block);
    }
    blocks
}

// Connect every word with the closest one after it on the same line
fn group_words<Rect>(mut words: Vec<Word<Rect>>) -> Vec<Vec<Word<Rect>>> {
    let height = median(words.iter().map(|word| word.height));
    let slope = median(
        words
            .iter()
            .filter(|word| word.end.0 - word.start.0 > height * 3.0)
            .map(|word| (word.end.1 - word.start.1) / (word.end.0 - word.start.0)),
    );
    let slope = if slope.abs() > 0.9 { 0.0 } else { slope };
    words.sort_by(|a, b| a.start.0.total_cmp(&b.start.0));
    let mut lines: Vec<Vec<Word<Rect>>> = Vec::new();
    for word in words {
        let closest = lines
            .iter_mut()
            .filter_map(|line| {
                let last = line.last()?;
                let gap = word.start.0 - last.end.0;
                let offset = (word.start.1 - last.end.1 - gap * slope).abs();
                let near = gap > -height * 0.5 && gap < height * WORD_GAP && offset < height * 0.45;
                near.then_some((offset, line))
            })
            .min_by(|(a, _), (b, _)| a.total_cmp(b));
        match closest {
            Some((_, line)) => line.push(word),
            None => lines.push(vec![word]),
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_scale() {
        let image = Image {
            luma: vec![0, 10, 20, 30, 40, 50, 60, 70],
            width: 4,
            height: 2,
        };
        let small = image.scale(&image.area(), 0.5);
        assert_eq!((small.width, small.height), (2, 1));
        assert_eq!(small.luma, [25, 45]);
        let area = Area {
            left: 2,
            top: 0,
            width: 2,
            height: 1,
        };
        let large = image.scale(&area, 2.0);
        assert_eq!((large.width, large.height), (4, 2));
        assert_eq!((large.luma[0], large.luma[3]), (20, 30));
    }

    #[test]
    fn test_group_words() {
        // Two columns with a row that goes down
        let word = |x: f32, y: f32| {
            to_word(
                [
                    (x, y),
                    (x + 30.0, y + 3.0),
                    (x, y + 10.0),
                    (x + 30.0, y + 13.0),
                ],
                x,
            )
        };
        let lines = group_words(vec![
            word(34.0, 4.0),
            word(0.0, 0.0),
            word(100.0, 10.0),
            word(0.0, 16.0),
        ]);
        let lines = lines
            .iter()
            .map(|line| line.iter().map(|word| word.rect).collect::<Vec<_>>())
            .collect::<Vec<_>>();
        assert_eq!(lines, [vec![0.0, 34.0], vec![0.0], vec![100.0]]);
    }

    #[test]
    fn test_descriptions() {
        let cell = |text: &str, x: f32, width: f32| Cell {
            text: text.to_string(),
            start: (x, 40.0),
            end: (x + width, 42.0),
            height: 20.0,
        };
        let reading = Reading {
            scale: 1.0,
            cells: vec![
                cell("SO", 0.0, 30.0),
                cell("4422 8219", 100.0, 90.0),
                cell("Achter bord", 300.0, 110.0),
            ],
        };
        let known = reading.descriptions(0.5);
        assert_eq!(known.len(), 1);
        assert_eq!(known[0].text, "Achter bord");
        assert_eq!(
            (known[0].start, known[0].end),
            ((150.0, 20.0), (205.0, 21.0))
        );
        let place = |x: f32, width: f32| Cell {
            text: String::new(),
            start: (x, 21.0),
            end: (x + width, 21.0),
            height: 10.0,
        };
        assert!(is_same_place(&known[0], &place(152.0, 54.0)));
        // The words are grouped in another way in this size
        assert!(!is_same_place(&known[0], &place(152.0, 30.0)));
    }

    #[test]
    fn test_rotate_right() {
        let image = Image {
            luma: vec![1, 2, 3, 4, 5, 6],
            width: 3,
            height: 2,
        }
        .rotate_right();
        assert_eq!((image.width, image.height), (2, 3));
        assert_eq!(image.luma, [4, 1, 5, 2, 6, 3]);
    }

    #[test]
    fn test_find_blocks() {
        let word = |x: f32, y: f32| {
            let corners = [(x, y), (x + 30.0, y), (x, y + 10.0), (x + 30.0, y + 10.0)];
            to_word(corners, ())
        };
        // A column that stands apart belongs to the sheet, but a thing far next to it doesn't
        let words = [
            word(0.0, 0.0),
            word(0.0, 100.0),
            word(200.0, 0.0),
            word(200.0, 100.0),
            word(600.0, 0.0),
        ];
        let mut sizes = find_blocks(&words, 10.0)
            .iter()
            .map(Vec::len)
            .collect::<Vec<_>>();
        sizes.sort_unstable();
        assert_eq!(sizes, [1, 4]);
    }
}
