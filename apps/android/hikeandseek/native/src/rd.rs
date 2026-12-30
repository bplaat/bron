/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Converts between the Dutch RD grid (Rijksdriehoek, EPSG:28992) and WGS84, with the
//! approximation polynomials of Schreutelkamp and Strang van Hees that are accurate to about a meter

const X0: f64 = 155_000.0;
const Y0: f64 = 463_000.0;
const LAT0: f64 = 52.155_174_40;
const LON0: f64 = 5.387_206_21;

/// A polynomial as (power of the first variable, power of the second variable, coefficient)
type Terms = [(i32, i32, f64)];

const LAT_TERMS: &Terms = &[
    (0, 1, 3235.65389),
    (2, 0, -32.58297),
    (0, 2, -0.2475),
    (2, 1, -0.84978),
    (0, 3, -0.0655),
    (2, 2, -0.01709),
    (1, 0, -0.00738),
    (4, 0, 0.0053),
    (2, 3, -0.00039),
    (4, 1, 0.00033),
    (1, 1, -0.00012),
];
const LON_TERMS: &Terms = &[
    (1, 0, 5260.52916),
    (1, 1, 105.94684),
    (1, 2, 2.45656),
    (3, 0, -0.81885),
    (1, 3, 0.05594),
    (3, 1, -0.05607),
    (0, 1, 0.01199),
    (3, 2, -0.00256),
    (1, 4, 0.00128),
    (0, 2, 0.00022),
    (2, 0, -0.00022),
    (5, 0, 0.00026),
];
const X_TERMS: &Terms = &[
    (0, 1, 190_094.945),
    (1, 1, -11_832.228),
    (2, 1, -114.221),
    (0, 3, -32.391),
    (1, 0, -0.705),
    (3, 1, -2.34),
    (1, 3, -0.608),
    (0, 2, -0.008),
    (2, 3, 0.148),
];
const Y_TERMS: &Terms = &[
    (1, 0, 309_056.544),
    (0, 2, 3638.893),
    (2, 0, 73.077),
    (1, 2, -157.984),
    (3, 0, 59.788),
    (0, 1, 0.433),
    (2, 2, -6.439),
    (1, 1, -0.032),
    (0, 4, 0.092),
    (1, 4, -0.054),
];

fn evaluate(terms: &Terms, a: f64, b: f64) -> f64 {
    terms
        .iter()
        .map(|&(p, q, coefficient)| coefficient * a.powi(p) * b.powi(q))
        .sum()
}

/// The latitude and longitude of an RD coordinate in meters
pub(crate) fn to_wgs84(x: f64, y: f64) -> (f64, f64) {
    let (dx, dy) = ((x - X0) * 1e-5, (y - Y0) * 1e-5);
    (
        LAT0 + evaluate(LAT_TERMS, dx, dy) / 3600.0,
        LON0 + evaluate(LON_TERMS, dx, dy) / 3600.0,
    )
}

/// The RD coordinate in meters of a latitude and longitude, less accurate far outside the Netherlands
pub(crate) fn from_wgs84(lat: f64, lon: f64) -> (f64, f64) {
    let (dlat, dlon) = ((lat - LAT0) * 0.36, (lon - LON0) * 0.36);
    (
        X0 + evaluate(X_TERMS, dlat, dlon),
        Y0 + evaluate(Y_TERMS, dlat, dlon),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_known_points() {
        // The origin of the grid in Amersfoort and the Westertoren in Amsterdam
        for (x, y, lat, lon) in [
            (155_000.0, 463_000.0, 52.155_174, 5.387_206),
            (120_700.723, 487_525.502, 52.374_53, 4.883_53),
        ] {
            let (actual_lat, actual_lon) = to_wgs84(x, y);
            assert!((actual_lat - lat).abs() < 2e-5, "{actual_lat} {lat}");
            assert!((actual_lon - lon).abs() < 2e-5, "{actual_lon} {lon}");
            let (actual_x, actual_y) = from_wgs84(actual_lat, actual_lon);
            assert!((actual_x - x).abs() < 1.0, "{actual_x} {x}");
            assert!((actual_y - y).abs() < 1.0, "{actual_y} {y}");
        }
    }
}
