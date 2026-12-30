/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Writes checkpoints as a GPX file for navigation apps and Garmin devices

use std::fmt::Write;

use serde::Deserialize;

#[derive(Deserialize)]
pub(crate) struct Request {
    pub(crate) name: String,
    /// The current time in ISO 8601
    pub(crate) time: String,
    pub(crate) points: Vec<Waypoint>,
}

#[derive(Deserialize)]
pub(crate) struct Waypoint {
    pub(crate) id: String,
    #[serde(default)]
    pub(crate) description: String,
    pub(crate) lat: f64,
    pub(crate) lon: f64,
    /// Like `#2979ff`
    pub(crate) color: String,
}

fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for char in text.chars() {
        match char {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            char if char.is_control() => escaped.push(' '),
            char => escaped.push(char),
        }
    }
    escaped
}

pub(crate) fn write(request: &Request) -> String {
    let mut gpx = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<gpx version="1.1" creator="Hike and Seek" xmlns="http://www.topografix.com/GPX/1/1" xmlns:osmand="https://osmand.net/docs/technical/osmand-file-formats/osmand-gpx">
  <metadata>
    <name>{}</name>
    <time>{}</time>
  </metadata>
"#,
        escape(&request.name),
        escape(&request.time)
    );
    for point in &request.points {
        let _ = writeln!(
            gpx,
            r#"  <wpt lat="{:.6}" lon="{:.6}">
    <name>{}</name>
    <desc>{}</desc>
    <sym>Flag, Blue</sym>
    <extensions>
      <osmand:color>{}</osmand:color>
    </extensions>
  </wpt>"#,
            point.lat,
            point.lon,
            escape(&point.id),
            escape(&point.description),
            escape(&point.color),
        );
    }
    gpx.push_str("</gpx>\n");
    gpx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_write() {
        let gpx = write(&Request {
            name: "Hike & Seek".to_string(),
            time: "2026-02-15T12:00:00Z".to_string(),
            points: vec![Waypoint {
                id: "S3".to_string(),
                description: "Boom <3 \"links\"".to_string(),
                lat: 51.428_721_9,
                lon: 5.232_196_7,
                color: "#d65a00".to_string(),
            }],
        });
        assert!(gpx.contains("<name>Hike &amp; Seek</name>"));
        assert!(gpx.contains(r#"<wpt lat="51.428722" lon="5.232197">"#));
        assert!(gpx.contains("<name>S3</name>"));
        assert!(gpx.contains("<desc>Boom &lt;3 &quot;links&quot;</desc>"));
        assert!(gpx.contains("<osmand:color>#d65a00</osmand:color>"));
        assert!(gpx.ends_with("</gpx>\n"));
    }
}
