/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Converts UTM coordinates on the northern half of the earth and MGRS squares to WGS84

const RADIUS: f64 = 6_378_137.0;
const FLATTENING: f64 = 1.0 / 298.257_223_563;
const SCALE: f64 = 0.9996;
const FALSE_EASTING: f64 = 500_000.0;
/// The size of a MGRS square in meters
const SQUARE: f64 = 100_000.0;
/// The letters of the rows of MGRS squares, those start again every 2000 km
const ROWS: &str = "ABCDEFGHJKLMNPQRSTUV";

/// The latitude and longitude of an easting and northing in meters
pub(crate) fn to_wgs84(zone: u32, easting: f64, northing: f64) -> (f64, f64) {
    // The series of Krueger, which are accurate to less than a millimeter
    let n = FLATTENING / (2.0 - FLATTENING);
    let radius = RADIUS / (1.0 + n) * (1.0 + n.powi(2) / 4.0 + n.powi(4) / 64.0);
    let beta = [
        n / 2.0 - 2.0 / 3.0 * n.powi(2) + 37.0 / 96.0 * n.powi(3),
        n.powi(2) / 48.0 + n.powi(3) / 15.0,
        17.0 / 480.0 * n.powi(3),
    ];
    let delta = [
        2.0 * n - 2.0 / 3.0 * n.powi(2) - 2.0 * n.powi(3),
        7.0 / 3.0 * n.powi(2) - 8.0 / 5.0 * n.powi(3),
        56.0 / 15.0 * n.powi(3),
    ];
    let xi = northing / (SCALE * radius);
    let eta = (easting - FALSE_EASTING) / (SCALE * radius);
    let (mut xi_sphere, mut eta_sphere) = (xi, eta);
    for (index, beta) in beta.into_iter().enumerate() {
        let factor = 2.0 * (index + 1) as f64;
        xi_sphere -= beta * (factor * xi).sin() * (factor * eta).cosh();
        eta_sphere -= beta * (factor * xi).cos() * (factor * eta).sinh();
    }
    let chi = (xi_sphere.sin() / eta_sphere.cosh()).asin();
    let lat = chi
        + delta
            .into_iter()
            .enumerate()
            .map(|(index, delta)| delta * (2.0 * (index + 1) as f64 * chi).sin())
            .sum::<f64>();
    let lon = eta_sphere.sinh().atan2(xi_sphere.cos());
    (
        lat.to_degrees(),
        lon.to_degrees() + f64::from(zone) * 6.0 - 183.0,
    )
}

/// The zone, easting and northing of the corner of a MGRS square like `FT`. The letters repeat over
/// the world, so this is the one in the zones 31 and 32 between 5400 and 6200 km north.
pub(crate) fn square_corner(column: char, row: char) -> Option<(u32, f64, f64)> {
    let (zone, columns, shift) = match column {
        'A'..='H' => (31, "ABCDEFGH", 0),
        _ => (32, "JKLMNPQR", 5),
    };
    let column = columns.find(column)? + 1;
    let row = (ROWS.find(row)? + ROWS.len() - shift) % ROWS.len();
    let row = (54..=61).find(|hundreds| hundreds % ROWS.len() == row)?;
    Some((zone, column as f64 * SQUARE, row as f64 * SQUARE))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_to_wgs84() {
        // The middle of a zone, and a point calculated with the formulas of Snyder
        let (lat, lon) = to_wgs84(31, 500_000.0, 0.0);
        assert!(lat.abs() < 1e-9 && (lon - 3.0).abs() < 1e-9);
        let (lat, lon) = to_wgs84(31, 663_304.09, 5_780_984.49);
        assert!((lat - 52.155_174).abs() < 1e-6, "{lat}");
        assert!((lon - 5.387_206).abs() < 1e-6, "{lon}");
        let (lat, lon) = to_wgs84(32, 328_386.776, 5_763_989.367);
        assert!((lat - 52.0).abs() < 1e-6, "{lat}");
        assert!((lon - 6.5).abs() < 1e-6, "{lon}");
    }

    #[test]
    fn test_square_corner() {
        assert_eq!(square_corner('F', 'T'), Some((31, 600_000.0, 5_700_000.0)));
        assert_eq!(square_corner('F', 'U'), Some((31, 600_000.0, 5_800_000.0)));
        assert_eq!(square_corner('L', 'C'), Some((32, 300_000.0, 5_700_000.0)));
        assert_eq!(square_corner('I', 'T'), None);
        assert_eq!(square_corner('F', 'I'), None);
        assert_eq!(square_corner('F', 'H'), None);
    }
}
