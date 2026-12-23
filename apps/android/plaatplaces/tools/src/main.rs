/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Generates the map assets of PlaatPlaces from Natural Earth data.
//!
//! The borders are written as SVG path data in units of 0.01 degree, see the README of the app.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::{env, fs};

use anyhow::{Context, Result, bail};
use serde_json::Value;
use small_http::{Request, Status};

const NATURAL_EARTH_URL: &str = "https://raw.githubusercontent.com/nvkelso/natural-earth-vector/f1890d9f152c896d250a77557a5751a93d494776/geojson";
const UNITS_PER_DEGREE: f64 = 100.0;
const COUNTRY_TOLERANCE: f64 = 4.0;
const REGION_TOLERANCE: f64 = 3.0;
const EARTH_RADIUS_KM: f64 = 6371.0088;

/// Pieces that belong to a bigger country for a traveller from the Netherlands
const COUNTRY_MERGES: &[(&str, &str)] = &[
    ("ATC", "AUS"),
    ("BJN", "KAZ"),
    ("BRI", "BRA"),
    ("BRT", "EGY"),
    ("CLP", "FRA"),
    ("CNM", "CYP"),
    ("CSI", "AUS"),
    ("CYN", "CYP"),
    ("ESB", "CYP"),
    ("IOA", "AUS"),
    ("KAS", "IND"),
    ("SOL", "SOM"),
    ("USG", "CUB"),
    ("WSB", "CYP"),
];

/// Disputed reefs nobody travels to
const DROPPED_COUNTRIES: &[&str] = &["PGA", "SCR"];

/// Countries where Natural Earth has more regions than travellers count, grouped by a property
const REGION_GROUPS: &[(&str, &str)] = &[
    ("AZE", "region"),
    ("FRA", "region"),
    ("GBR", "geonunit"),
    ("HUN", "region"),
    ("ITA", "region"),
    ("LVA", "region"),
    ("MKD", "region"),
    ("MLT", "region"),
    ("PHL", "region"),
    ("SVN", "region"),
    ("UGA", "region"),
];

/// Dutch names of the region groups that differ from their own name
const REGION_GROUP_NAMES_NL: &[(&str, &str)] = &[
    ("England", "Engeland"),
    ("Northern Ireland", "Noord-Ierland"),
    ("Scotland", "Schotland"),
];

type Point = (i32, i32);
type Ring = Vec<Point>;
type Polygon = Vec<Ring>;

fn main() -> Result<()> {
    let output = Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets");
    let cache = env::temp_dir().join("plaatplaces-natural-earth");
    fs::create_dir_all(&output)?;
    fs::create_dir_all(&cache)?;

    let countries = read_countries(&load(&cache, "ne_10m_admin_0_countries_nld")?)?;
    write(&output, "countries.tsv", &countries_tsv(&countries))?;

    let (regions, borders) = regions_tsv(
        &countries,
        &load(&cache, "ne_10m_admin_1_states_provinces")?,
    );
    write(&output, "regions.tsv", &regions)?;
    write(&output, "borders.tsv", &borders)?;

    let cities = cities_tsv(&countries, &load(&cache, "ne_10m_populated_places_simple")?);
    write(&output, "cities.tsv", &cities)?;

    let airports = airports_tsv(&countries, &load(&cache, "ne_10m_airports")?);
    write(&output, "airports.tsv", &airports)?;
    Ok(())
}

// MARK: Input
fn load(cache: &Path, name: &str) -> Result<Value> {
    let path = cache.join(format!("{name}.geojson"));
    if !path.exists() {
        let url = format!("{NATURAL_EARTH_URL}/{name}.geojson");
        println!("Downloading {url}");
        let response = Request::get(&url)
            .fetch()
            .map_err(|error| anyhow::anyhow!("Can't fetch {url}: {error}"))?;
        if response.status != Status::Ok {
            bail!("Can't fetch {url}: {}", response.status);
        }
        fs::write(&path, response.body)?;
    }
    serde_json::from_slice(&fs::read(&path)?).with_context(|| format!("Can't parse {name}"))
}

fn features(data: &Value) -> impl Iterator<Item = &Value> {
    data["features"].as_array().into_iter().flatten()
}

fn property<'a>(feature: &'a Value, key: &str) -> &'a str {
    feature["properties"][key].as_str().unwrap_or_default()
}

fn quantize(lon: f64, lat: f64) -> Point {
    (
        (lon * UNITS_PER_DEGREE).round() as i32,
        (-lat * UNITS_PER_DEGREE).round() as i32,
    )
}

fn point_property(feature: &Value, lon: &str, lat: &str) -> Option<Point> {
    let properties = &feature["properties"];
    Some(quantize(
        properties[lon].as_f64()?,
        properties[lat].as_f64()?,
    ))
}

fn read_polygons(geometry: &Value) -> Vec<Polygon> {
    let coordinates = &geometry["coordinates"];
    let polygons = match geometry["type"].as_str() {
        Some("Polygon") => vec![coordinates],
        Some("MultiPolygon") => coordinates.as_array().into_iter().flatten().collect(),
        _ => Vec::new(),
    };
    polygons
        .into_iter()
        .map(|polygon| {
            polygon
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(read_ring)
                .collect::<Polygon>()
        })
        .filter(|polygon| !polygon.is_empty())
        .collect()
}

fn read_ring(ring: &Value) -> Option<Ring> {
    // Quantizing collapses thin spits to spikes that go out and back over the same points, they are left out
    let mut points: Ring = Vec::new();
    for coordinate in ring.as_array()? {
        let point = quantize(coordinate[0].as_f64()?, coordinate[1].as_f64()?);
        if points.last() == Some(&point) {
            continue;
        }
        if points.len() >= 2 && points[points.len() - 2] == point {
            points.pop();
        } else {
            points.push(point);
        }
    }
    loop {
        let length = points.len();
        if length >= 2 && points[0] == points[length - 1] {
            points.pop();
        } else if length >= 3 && points[length - 2] == points[0] {
            points.truncate(length - 2);
        } else if length >= 3 && points[length - 1] == points[1] {
            points.remove(0);
            points.pop();
        } else {
            break;
        }
    }
    (points.len() >= 3).then_some(points)
}

// MARK: Geometry
fn radians(units: i32) -> f64 {
    (units as f64 / UNITS_PER_DEGREE).to_radians()
}

/// Signed area of a ring on the sphere in km²
fn ring_area(ring: &[Point]) -> f64 {
    let length = ring.len();
    let total = (0..length)
        .map(|index| {
            let lower = ring[index];
            let middle = ring[(index + 1) % length];
            let upper = ring[(index + 2) % length];
            (radians(upper.0) - radians(lower.0)) * -radians(middle.1).sin()
        })
        .sum::<f64>();
    total * EARTH_RADIUS_KM * EARTH_RADIUS_KM / 2.0
}

fn polygons_area(polygons: &[Polygon]) -> f64 {
    polygons
        .iter()
        .map(|polygon| {
            polygon
                .iter()
                .map(|ring| ring_area(ring))
                .sum::<f64>()
                .abs()
        })
        .sum()
}

fn planar_area(ring: &[Point]) -> f64 {
    let length = ring.len();
    let twice = (0..length)
        .map(|index| {
            let (ax, ay) = ring[index];
            let (bx, by) = ring[(index + 1) % length];
            ax as f64 * by as f64 - bx as f64 * ay as f64
        })
        .sum::<f64>();
    twice.abs() / 2.0
}

fn bounds(points: &[Point]) -> [i32; 4] {
    points.iter().fold(
        [i32::MAX, i32::MAX, i32::MIN, i32::MIN],
        |[min_x, min_y, max_x, max_y], &(x, y)| {
            [min_x.min(x), min_y.min(y), max_x.max(x), max_y.max(y)]
        },
    )
}

/// The bounds of the main land of a feature with the islands near it, so far away territories don't zoom out the map
fn focus_bounds(rings: &[Ring], label: Point) -> [i32; 4] {
    let Some(main) = rings
        .iter()
        .max_by(|a, b| planar_area(a).total_cmp(&planar_area(b)))
    else {
        return [label.0 - 10, label.1 - 10, label.0 + 10, label.1 + 10];
    };
    let [min_x, min_y, max_x, max_y] = bounds(main);
    let margin = (max_x - min_x).max(max_y - min_y) / 2;
    let near = [
        min_x - margin,
        min_y - margin,
        max_x + margin,
        max_y + margin,
    ];
    rings
        .iter()
        .map(|ring| bounds(ring))
        .filter(|b| b[0] <= near[2] && b[2] >= near[0] && b[1] <= near[3] && b[3] >= near[1])
        .fold([min_x, min_y, max_x, max_y], |a, b| {
            [
                a[0].min(b[0]),
                a[1].min(b[1]),
                a[2].max(b[2]),
                a[3].max(b[3]),
            ]
        })
}

fn contains(polygons: &[Polygon], (x, y): Point) -> bool {
    let mut inside = false;
    for ring in polygons.iter().flatten() {
        let length = ring.len();
        for index in 0..length {
            let (ax, ay) = ring[index];
            let (bx, by) = ring[(index + 1) % length];
            if (ay > y) != (by > y)
                && (x as f64) < (bx - ax) as f64 * (y - ay) as f64 / (by - ay) as f64 + ax as f64
            {
                inside = !inside;
            }
        }
    }
    inside
}

fn segment_distance(point: Point, start: Point, end: Point) -> f64 {
    let (px, py) = (point.0 as f64, point.1 as f64);
    let (ax, ay) = (start.0 as f64, start.1 as f64);
    let (dx, dy) = (end.0 as f64 - ax, end.1 as f64 - ay);
    let length = dx * dx + dy * dy;
    let t = if length > 0.0 {
        (((px - ax) * dx + (py - ay) * dy) / length).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (px - ax - t * dx).hypot(py - ay - t * dy)
}

/// Douglas-Peucker, a closed arc keeps at least four points so small islands stay visible
fn simplify(points: &[Point], tolerance: f64) -> Vec<Point> {
    let last = points.len() - 1;
    let mut keep = vec![false; points.len()];
    keep[0] = true;
    keep[last] = true;
    let farthest = |start: usize, end: usize| {
        (start + 1..end)
            .map(|index| {
                (
                    index,
                    segment_distance(points[index], points[start], points[end]),
                )
            })
            .max_by(|a, b| a.1.total_cmp(&b.1))
    };

    let mut stack = vec![(0, last)];
    if points[0] == points[last]
        && let Some((middle, _)) = farthest(0, last)
    {
        keep[middle] = true;
        stack = vec![(0, middle), (middle, last)];
        for (start, end) in [(0, middle), (middle, last)] {
            if let Some((index, _)) = farthest(start, end) {
                keep[index] = true;
            }
        }
    }
    while let Some((start, end)) = stack.pop() {
        if let Some((index, distance)) = farthest(start, end)
            && distance > tolerance
        {
            keep[index] = true;
            stack.push((start, index));
            stack.push((index, end));
        }
    }
    points
        .iter()
        .zip(keep)
        .filter_map(|(point, keep)| keep.then_some(*point))
        .collect()
}

// MARK: Topology
#[derive(Clone, Copy)]
struct ArcRef {
    arc: usize,
    reversed: bool,
}

/// The rings of all features split into arcs at the points where neighbours meet, every shared border is one arc,
/// so it is simplified the same way for both sides and the map has no gaps or overlaps
struct Topology {
    arcs: Vec<Vec<Point>>,
    features: Vec<Vec<Vec<ArcRef>>>,
}

impl Topology {
    fn new(features: &[&[Polygon]], tolerance: f64) -> Self {
        // A point is a junction when it has different neighbours in different rings
        let mut neighbours = HashMap::<Point, Option<(Point, Point)>>::new();
        for ring in features
            .iter()
            .flat_map(|polygons| polygons.iter().flatten())
        {
            let length = ring.len();
            for index in 0..length {
                let previous = ring[(index + length - 1) % length];
                let next = ring[(index + 1) % length];
                let pair = Some((previous.min(next), previous.max(next)));
                neighbours
                    .entry(ring[index])
                    .and_modify(|existing| {
                        if *existing != pair {
                            *existing = None;
                        }
                    })
                    .or_insert(pair);
            }
        }

        let mut arcs = Vec::new();
        let mut arc_ids = HashMap::<Vec<Point>, usize>::new();
        let features = features
            .iter()
            .map(|polygons| {
                polygons
                    .iter()
                    .flatten()
                    .map(|ring| {
                        split_ring(ring, &neighbours)
                            .into_iter()
                            .map(|arc| {
                                let reversed_arc = arc.iter().rev().copied().collect::<Vec<_>>();
                                let (key, reversed) = if reversed_arc < arc {
                                    (reversed_arc, true)
                                } else {
                                    (arc, false)
                                };
                                let arc = *arc_ids.entry(key).or_insert_with_key(|key| {
                                    arcs.push(key.clone());
                                    arcs.len() - 1
                                });
                                ArcRef { arc, reversed }
                            })
                            .collect()
                    })
                    .collect()
            })
            .collect();
        Self {
            arcs: arcs.iter().map(|arc| simplify(arc, tolerance)).collect(),
            features,
        }
    }

    fn arc_points(&self, arc_ref: ArcRef) -> Vec<Point> {
        let mut points = self.arcs[arc_ref.arc].clone();
        if arc_ref.reversed {
            points.reverse();
        }
        points
    }

    /// The rings of the union of the features, arcs used an even number of times are between them and left out
    fn dissolve(&self, features: &[usize]) -> Vec<Ring> {
        let arc_refs = || {
            features
                .iter()
                .flat_map(|&feature| self.features[feature].iter().flatten())
        };
        let mut counts = HashMap::<usize, usize>::new();
        for arc_ref in arc_refs() {
            *counts.entry(arc_ref.arc).or_default() += 1;
        }
        let mut kept = HashSet::new();
        let arcs = arc_refs()
            .filter(|arc_ref| counts[&arc_ref.arc] % 2 == 1 && kept.insert(arc_ref.arc))
            .map(|&arc_ref| self.arc_points(arc_ref))
            .collect::<Vec<_>>();

        let mut ends = HashMap::<Point, Vec<usize>>::new();
        for (index, arc) in arcs.iter().enumerate() {
            ends.entry(arc[0]).or_default().push(index);
            ends.entry(arc[arc.len() - 1]).or_default().push(index);
        }
        let mut used = vec![false; arcs.len()];
        let mut rings = Vec::new();
        for start in 0..arcs.len() {
            if used[start] {
                continue;
            }
            used[start] = true;
            let mut ring = arcs[start].clone();
            while let (Some(&first), Some(&end)) = (ring.first(), ring.last())
                && first != end
            {
                let Some(&next) = ends[&end].iter().find(|&&index| !used[index]) else {
                    break;
                };
                used[next] = true;
                let arc = &arcs[next];
                if arc[0] == end {
                    ring.extend(&arc[1..]);
                } else {
                    ring.extend(arc.iter().rev().skip(1));
                }
            }
            if ring.len() > 1 && ring.first() == ring.last() {
                ring.pop();
            }
            if ring.len() >= 3 {
                rings.push(ring);
            }
        }
        rings
    }
}

fn split_ring(
    ring: &[Point],
    neighbours: &HashMap<Point, Option<(Point, Point)>>,
) -> Vec<Vec<Point>> {
    let length = ring.len();
    let junctions = (0..length)
        .filter(|&index| neighbours[&ring[index]].is_none())
        .collect::<Vec<_>>();

    // A ring without junctions is one closed arc, it starts at its smallest point so the same ring always gives
    // the same arc
    if junctions.is_empty() {
        let start = (0..length)
            .min_by_key(|&index| ring[index])
            .unwrap_or_default();
        let forward = ring[(start + 1) % length] < ring[(start + length - 1) % length];
        return vec![
            (0..=length)
                .map(|step| {
                    let step = step % length;
                    ring[if forward {
                        (start + step) % length
                    } else {
                        (start + length - step) % length
                    }]
                })
                .collect(),
        ];
    }

    junctions
        .iter()
        .enumerate()
        .map(|(index, &start)| {
            let end = junctions[(index + 1) % junctions.len()];
            let steps = match (end + length - start) % length {
                0 => length,
                steps => steps,
            };
            (0..=steps)
                .map(|step| ring[(start + step) % length])
                .collect()
        })
        .collect()
}

// MARK: Output
fn write(output: &Path, name: &str, contents: &str) -> Result<()> {
    println!(
        "Writing {name}: {} lines, {} KB",
        contents.lines().count(),
        contents.len() / 1024
    );
    fs::write(output.join(name), contents)?;
    Ok(())
}

fn clean(text: &str) -> String {
    text.replace(['\t', '\n'], " ")
}

fn push_number(path: &mut String, number: i32, after_command: bool) {
    if !after_command && number >= 0 {
        path.push(' ');
    }
    path.push_str(&number.to_string());
}

/// SVG path data with a move to the first point and relative lines to the others
fn push_points(path: &mut String, points: &[Point]) {
    path.push('M');
    push_number(path, points[0].0, true);
    push_number(path, points[0].1, false);
    path.push('l');
    for (index, pair) in points.windows(2).enumerate() {
        push_number(path, pair[1].0 - pair[0].0, index == 0);
        push_number(path, pair[1].1 - pair[0].1, false);
    }
}

/// The rings that are big enough to draw, small islands are left out but the biggest ring always stays
fn drawn_rings(rings: Vec<Ring>, tolerance: f64) -> Vec<Ring> {
    let min_area = tolerance * tolerance * 4.0;
    let biggest = rings
        .iter()
        .map(|ring| planar_area(ring))
        .fold(0.0, f64::max);
    rings
        .into_iter()
        .filter(|ring| {
            let area = planar_area(ring);
            area >= min_area || area == biggest
        })
        .collect()
}

fn rings_path(rings: &[Ring]) -> String {
    let mut path = String::new();
    for ring in rings {
        push_points(&mut path, ring);
        path.push('z');
    }
    path
}

// MARK: Countries
struct Country {
    code: String,
    iso2: String,
    continent: &'static str,
    sovereign: bool,
    label: Point,
    name_en: String,
    name_nl: String,
    polygons: Vec<Polygon>,
}

fn continent(feature: &Value) -> &'static str {
    match property(feature, "CONTINENT") {
        "Africa" => "AF",
        "Antarctica" => "AN",
        "Asia" => "AS",
        "Europe" => "EU",
        "North America" => "NA",
        "Oceania" => "OC",
        "South America" => "SA",
        // Islands in the open ocean get the continent of their UN region
        _ => match property(feature, "REGION_UN") {
            "Africa" => "AF",
            "Asia" => "AS",
            "Europe" => "EU",
            "Oceania" => "OC",
            "Americas" => "SA",
            _ => "AN",
        },
    }
}

fn country_code(code: &str) -> &str {
    COUNTRY_MERGES
        .iter()
        .find(|(from, _)| *from == code)
        .map_or(code, |(_, to)| to)
}

fn read_countries(data: &Value) -> Result<BTreeMap<String, Country>> {
    let mut countries = BTreeMap::new();
    let mut merges = Vec::new();
    for feature in features(data) {
        let code = property(feature, "ADM0_A3");
        if DROPPED_COUNTRIES.contains(&code) {
            continue;
        }
        let polygons = read_polygons(&feature["geometry"]);
        if country_code(code) != code {
            merges.push((country_code(code).to_string(), polygons));
            continue;
        }
        let kind = property(feature, "TYPE");
        let iso2 = property(feature, "ISO_A2_EH");
        countries.insert(
            code.to_string(),
            Country {
                code: code.to_string(),
                iso2: if iso2 == "-99" {
                    String::new()
                } else {
                    iso2.to_string()
                },
                continent: continent(feature),
                sovereign: matches!(kind, "Sovereign country" | "Sovereignty")
                    || (matches!(kind, "Country" | "Disputed")
                        && property(feature, "ADMIN") == property(feature, "SOVEREIGNT")),
                label: point_property(feature, "LABEL_X", "LABEL_Y").unwrap_or_default(),
                name_en: clean(property(feature, "NAME_EN")),
                name_nl: clean(property(feature, "NAME_NL")),
                polygons,
            },
        );
    }
    for (code, polygons) in merges {
        countries
            .get_mut(&code)
            .with_context(|| format!("Country {code} to merge into is missing"))?
            .polygons
            .extend(polygons);
    }
    println!(
        "{} countries and territories, {} countries",
        countries.len(),
        countries
            .values()
            .filter(|country| country.sovereign)
            .count()
    );
    Ok(countries)
}

fn countries_tsv(countries: &BTreeMap<String, Country>) -> String {
    let polygons = countries
        .values()
        .map(|country| country.polygons.as_slice())
        .collect::<Vec<_>>();
    let topology = Topology::new(&polygons, COUNTRY_TOLERANCE);
    let rings = (0..countries.len())
        .map(|index| drawn_rings(topology.dissolve(&[index]), COUNTRY_TOLERANCE))
        .collect::<Vec<_>>();

    // The points on the land borders, they are in the rings of more than one country
    let mut owners = HashMap::<Point, Option<usize>>::new();
    for (index, country_rings) in rings.iter().enumerate() {
        for &point in country_rings.iter().flatten() {
            owners
                .entry(point)
                .and_modify(|owner| {
                    if *owner != Some(index) {
                        *owner = None;
                    }
                })
                .or_insert(Some(index));
        }
    }

    let mut tsv = String::new();
    for (country, mut rings) in countries.values().zip(rings) {
        let [min_x, min_y, max_x, max_y] = focus_bounds(&rings, country.label);
        // The rings on a land border first, the ocean islands after them
        rings.sort_by_key(|ring| ring.iter().all(|point| owners[point].is_some()));
        let land_rings = rings
            .iter()
            .filter(|ring| ring.iter().any(|point| owners[point].is_none()))
            .count();
        tsv.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{},{}\t{min_x},{min_y},{max_x},{max_y}\t{land_rings}\t{}\t{}\t{}\n",
            country.code,
            country.iso2,
            country.continent,
            u8::from(country.sovereign),
            polygons_area(&country.polygons).round().abs(),
            country.label.0,
            country.label.1,
            country.name_en,
            country.name_nl,
            rings_path(&rings)
        ));
    }
    tsv
}

// MARK: Regions
struct Region {
    country: String,
    name_en: String,
    name_nl: String,
    area: f64,
    label: Point,
    label_area: f64,
    features: Vec<usize>,
}

fn regions_tsv(countries: &BTreeMap<String, Country>, data: &Value) -> (String, String) {
    let mut polygons = Vec::new();
    let mut regions = BTreeMap::<String, Region>::new();
    for feature in features(data) {
        let country = country_code(property(feature, "adm0_a3"));
        if !countries.contains_key(country) {
            continue;
        }
        let name = property(feature, "name");
        let group = REGION_GROUPS
            .iter()
            .find(|(code, _)| *code == country)
            .map(|(_, key)| property(feature, key))
            .filter(|group| !group.is_empty());
        let (code, name_en, name_nl) = match group {
            Some(group) => (
                format!("{country}:{group}"),
                group,
                REGION_GROUP_NAMES_NL
                    .iter()
                    .find(|(en, _)| *en == group)
                    .map_or(group, |(_, nl)| nl),
            ),
            None => (
                property(feature, "adm1_code").to_string(),
                name,
                match property(feature, "name_nl") {
                    "" => name,
                    name_nl => name_nl,
                },
            ),
        };
        let feature_polygons = read_polygons(&feature["geometry"]);
        let region = regions.entry(clean(&code)).or_insert_with(|| Region {
            country: country.to_string(),
            name_en: clean(name_en),
            name_nl: clean(name_nl),
            area: 0.0,
            label: Point::default(),
            label_area: 0.0,
            features: Vec::new(),
        });
        // A region made from more features is labeled at its biggest feature
        let area = polygons_area(&feature_polygons);
        if area.abs() > region.label_area {
            region.label = point_property(feature, "longitude", "latitude").unwrap_or_default();
            region.label_area = area.abs();
        }
        region.area += area;
        region.features.push(polygons.len());
        polygons.push(feature_polygons);
    }

    // Only countries with more than one region have regions to track
    let mut region_counts = HashMap::<String, usize>::new();
    for region in regions.values() {
        *region_counts.entry(region.country.clone()).or_default() += 1;
    }
    let mut regions = regions
        .into_iter()
        .filter(|(_, region)| region_counts[region.country.as_str()] > 1)
        .collect::<Vec<_>>();
    regions.sort_by(|(_, a), (_, b)| a.country.cmp(&b.country).then(a.name_en.cmp(&b.name_en)));

    let slices = polygons.iter().map(Vec::as_slice).collect::<Vec<_>>();
    let topology = Topology::new(&slices, REGION_TOLERANCE);
    let mut regions_tsv = String::new();
    for (code, region) in &regions {
        regions_tsv.push_str(&format!(
            "{code}\t{}\t{}\t{},{}\t{}\t{}\t{}\n",
            region.country,
            region.area.round().abs(),
            region.label.0,
            region.label.1,
            region.name_en,
            region.name_nl,
            rings_path(&drawn_rings(
                topology.dissolve(&region.features),
                REGION_TOLERANCE
            ))
        ));
    }

    // The borders between the regions of each country, an arc used by two regions of the same country
    let mut borders = BTreeMap::<&str, String>::new();
    let mut arc_regions = HashMap::<usize, (&str, usize)>::new();
    let mut drawn = HashSet::new();
    for (region_index, (_, region)) in regions.iter().enumerate() {
        for &feature in &region.features {
            for &arc_ref in topology.features[feature].iter().flatten() {
                match arc_regions.get(&arc_ref.arc) {
                    Some(&(country, other))
                        if country == region.country && other != region_index =>
                    {
                        if drawn.insert(arc_ref.arc) {
                            push_points(
                                borders.entry(country).or_default(),
                                &topology.arcs[arc_ref.arc],
                            );
                        }
                    }
                    Some(_) => {}
                    None => {
                        arc_regions.insert(arc_ref.arc, (&region.country, region_index));
                    }
                }
            }
        }
    }
    let borders_tsv = borders
        .iter()
        .map(|(country, path)| format!("{country}\t{path}\n"))
        .collect();
    (regions_tsv, borders_tsv)
}

// MARK: Cities and airports
fn cities_tsv(countries: &BTreeMap<String, Country>, data: &Value) -> String {
    let mut cities = features(data)
        .filter_map(|feature| {
            let country = country_code(property(feature, "adm0_a3"));
            countries.contains_key(country).then_some(())?;
            let (x, y) = point_property(feature, "longitude", "latitude")?;
            let population = feature["properties"]["pop_max"]
                .as_i64()
                .unwrap_or_default();
            Some((country, population, x, y, clean(property(feature, "name"))))
        })
        .collect::<Vec<_>>();
    cities.sort_by(|a, b| a.0.cmp(b.0).then(b.1.cmp(&a.1)).then(a.4.cmp(&b.4)));
    cities
        .iter()
        .map(|(country, population, x, y, name)| {
            format!("{country}\t{x}\t{y}\t{population}\t{name}\n")
        })
        .collect()
}

fn airports_tsv(countries: &BTreeMap<String, Country>, data: &Value) -> String {
    let country_bounds = countries
        .values()
        .map(|country| {
            let points = country
                .polygons
                .iter()
                .flatten()
                .flatten()
                .copied()
                .collect::<Vec<_>>();
            (country, bounds(&points))
        })
        .collect::<Vec<_>>();
    let mut airports = features(data)
        .filter_map(|feature| {
            let iata = property(feature, "iata_code");
            if iata.is_empty() || property(feature, "type").contains("military") {
                return None;
            }
            let geometry = &feature["geometry"]["coordinates"];
            let point = quantize(geometry[0].as_f64()?, geometry[1].as_f64()?);
            let (country, _) = country_bounds.iter().find(|(country, b)| {
                point.0 >= b[0]
                    && point.0 <= b[2]
                    && point.1 >= b[1]
                    && point.1 <= b[3]
                    && contains(&country.polygons, point)
            })?;
            Some((
                iata,
                country.code.as_str(),
                point,
                clean(property(feature, "name")),
            ))
        })
        .collect::<Vec<_>>();
    airports.sort_by(|a, b| a.1.cmp(b.1).then(a.0.cmp(b.0)));
    airports
        .iter()
        .map(|(iata, country, (x, y), name)| format!("{iata}\t{country}\t{x}\t{y}\t{name}\n"))
        .collect()
}
