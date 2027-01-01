/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::fs;
use std::path::Path;

use base64::Engine;

use super::*;
use crate::math::{Color, vec3};
use crate::{AlphaMode, Assets, Collision, Marker, NodeKind, Prop, Scene};

fn png(width: u32, height: u32, pixel: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
    let pixels = (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .flat_map(|(x, y)| pixel(x, y))
        .collect();
    let bitmap = image::Bitmap::new(width, height, pixels).expect("Bitmap");
    image::encode(&bitmap, image::Format::Png).expect("Encode PNG")
}

/// A glTF with one red triangle in a child node, its buffer in a data URI.
fn triangle_gltf() -> String {
    let mut buffer = Vec::new();
    for value in [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0] {
        buffer.extend(value.to_le_bytes());
    }
    for index in [0u16, 1, 2, 0] {
        buffer.extend(index.to_le_bytes());
    }
    let data = base64::engine::general_purpose::STANDARD.encode(&buffer);
    format!(
        r#"{{
            "asset": {{ "version": "2.0" }},
            "scene": 0,
            "scenes": [{{ "nodes": [0] }}],
            "nodes": [
                {{ "name": "Root", "children": [1], "translation": [0, 2, 0] }},
                {{ "name": "Triangle", "mesh": 0, "extras": {{ "speed": 3, "enemy": true }} }}
            ],
            "meshes": [{{ "primitives": [{{ "attributes": {{ "POSITION": 0 }}, "indices": 1, "material": 0 }}] }}],
            "materials": [{{
                "pbrMetallicRoughness": {{ "baseColorFactor": [1, 0, 0, 1] }},
                "alphaMode": "MASK",
                "extensions": {{ "KHR_materials_unlit": {{}} }}
            }}],
            "accessors": [
                {{ "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3" }},
                {{ "bufferView": 1, "componentType": 5123, "count": 3, "type": "SCALAR" }}
            ],
            "bufferViews": [
                {{ "buffer": 0, "byteOffset": 0, "byteLength": 36 }},
                {{ "buffer": 0, "byteOffset": 36, "byteLength": 6 }}
            ],
            "buffers": [{{ "byteLength": 44, "uri": "data:application/octet-stream;base64,{data}" }}]
        }}"#
    )
}

fn write(root: &Path, path: &str, bytes: &[u8]) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().expect("Parent")).expect("Create folder");
    fs::write(path, bytes).expect("Write fixture");
}

fn fixtures(root: &Path) {
    write(root, "models/triangle.gltf", triangle_gltf().as_bytes());
    write(
        root,
        "textures/green.png",
        &png(2, 2, |_, _| [0, 255, 0, 255]),
    );
    write(
        root,
        "textures/red.png",
        &png(2, 2, |_, _| [255, 0, 0, 255]),
    );
    // Rises from black at the left to white at the right
    write(
        root,
        "terrain/height.png",
        &png(3, 3, |x, _| {
            [x as u8 * 127, x as u8 * 127, x as u8 * 127, 255]
        }),
    );
    // Green on the left half, red on the right half
    write(
        root,
        "terrain/splat.png",
        &png(2, 1, |x, _| {
            if x == 0 {
                [255, 0, 0, 0]
            } else {
                [0, 255, 0, 0]
            }
        }),
    );
    write(
        root,
        "scenes/car.scene.json",
        br#"{ "nodes": [{ "name": "Body", "mesh": { "shape": "box", "size": [2, 1, 4] }, "collision": { "shape": "box" } }] }"#,
    );
    write(
        root,
        "scenes/level.scene.json",
        br##"{
            "environment": {
                "sky": "#102030",
                "ambient": "#ffffff",
                "ambient_intensity": 0.5,
                "fog": { "color": "#808080", "start": 10, "end": 50 }
            },
            "terrain": {
                "heightmap": "../terrain/height.png",
                "splatmap": "../terrain/splat.png",
                "size": [20, 20],
                "height": 4,
                "layers": [{ "texture": "../textures/green.png" }, { "texture": "../textures/red.png" }]
            },
            "nodes": [
                { "id": "a", "name": "Sun", "light": { "type": "directional", "color": "#fff8e0" }, "rotation": [-45, 30, 0] },
                { "id": "b", "name": "Frog", "model": "../models/triangle.gltf", "position": [1, 0, 0], "tags": ["player"] },
                { "id": "c", "name": "Car 1", "scene": "car.scene.json", "position": [4, 0, 10], "tags": ["car"], "props": { "speed": 3 } },
                { "id": "d", "name": "Crate", "mesh": { "shape": "box", "size": [1, 1, 1] }, "material": { "texture": "../textures/green.png", "alpha": "cutout" } },
                { "id": "e", "name": "Lane", "marker": { "type": "spline", "points": [[0, 0, 0], [10, 0, 0]] } },
                { "id": "f", "name": "Group", "visible": false, "children": [{ "id": "g", "name": "Hidden", "marker": { "type": "point" } }] }
            ]
        }"##,
    );
}

fn cooked() -> (tempfile::TempDir, Assets) {
    let dir = tempfile::tempdir().expect("Temporary folder");
    let (source, output) = (dir.path().join("assets"), dir.path().join("out"));
    fixtures(&source);
    cook_dir(&source, &output).unwrap_or_else(|error| panic!("{error}"));
    (dir, Assets::from_dir(output))
}

#[test]
fn scenes_load_with_environment_models_prefabs_and_markers() {
    let (_dir, mut assets) = cooked();
    let scene = Scene::load(&mut assets, "scenes/level.scene.json").expect("Load scene");
    assert_eq!(scene.background, Color::hex(0x102030));
    assert!((scene.ambient_intensity - 0.5).abs() < 1e-6);
    assert_eq!(scene.fog.map(|fog| fog.end), Some(50.0));

    // The model keeps its node tree, material and extras
    let frog = scene.find("Frog").expect("Frog");
    assert!(scene.node(frog).has_tag("player"));
    let triangle = scene.find("Triangle").expect("Triangle");
    assert_eq!(scene.node(triangle).prop("speed"), Some(&Prop::Number(3.0)));
    assert_eq!(scene.node(triangle).world_position(), vec3(1.0, 2.0, 0.0));
    let NodeKind::Mesh { geometry, material } = &scene.node(triangle).kind else {
        panic!("Triangle is a mesh");
    };
    assert_eq!(geometry.indices(), [0, 1, 2]);
    assert_eq!(geometry.vertices()[0].normal, [0.0, 0.0, 1.0]);
    assert_eq!(material.color, Color::rgb(255, 0, 0));
    assert!(!material.lit && material.alpha == AlphaMode::Cutout);

    // The prefab is placed with its collision fitted to its box
    let car = scene.find_tagged("car").next().expect("Car");
    assert_eq!(
        scene.node(car).prop("speed").and_then(Prop::as_f32),
        Some(3.0)
    );
    let body = scene.find("Body").expect("Body");
    assert_eq!(scene.node(body).parent(), Some(car));
    assert_eq!(
        scene.node(body).collision,
        Some(Collision::Box {
            center: vec3(0.0, 0.0, 0.0),
            half_extents: vec3(1.0, 0.5, 2.0),
        })
    );

    let crate_node = scene.find("Crate").expect("Crate");
    let NodeKind::Mesh { material, .. } = &scene.node(crate_node).kind else {
        panic!("Crate is a mesh");
    };
    assert_eq!(
        material.texture.as_ref().map(crate::Texture::width),
        Some(2)
    );
    let lane = scene.find("Lane").expect("Lane");
    assert!(
        matches!(&scene.node(lane).kind, NodeKind::Marker(Marker::Spline { points }) if points.len() == 2)
    );
    assert!(
        !scene
            .node(scene.find("Hidden").expect("Hidden"))
            .is_world_visible()
    );
}

#[test]
fn terrain_heights_and_baked_splat_texture() {
    let (_dir, mut assets) = cooked();
    let scene = Scene::load(&mut assets, "scenes/level.scene.json").expect("Load scene");
    let terrain = scene.terrain.as_ref().expect("Terrain");
    assert!(terrain.height_at(-10.0, 0.0).abs() < 1e-5);
    assert!((terrain.height_at(10.0, 0.0) - 4.0 * 254.0 / 255.0).abs() < 1e-4);
    let texture = assets
        .texture("scenes/level.scene.json.terrain.png")
        .expect("Baked terrain texture");
    let pixels = &texture.0.data.pixels;
    let width = texture.width() as usize;
    assert_eq!(&pixels[..3], [0, 255, 0], "left is the first layer");
    assert_eq!(
        &pixels[(width - 1) * 4..(width - 1) * 4 + 3],
        [255, 0, 0],
        "right is the second"
    );
}

#[test]
fn scene_json_round_trips_without_defaults() {
    let json = r#"{ "nodes": [{ "id": "a", "name": "Crate", "mesh": { "shape": "box", "size": [1, 2, 3] }, "tags": ["box"] }] }"#;
    let scene = SceneFile::from_json(json.as_bytes()).expect("Parse");
    let written = scene.to_json();
    assert!(!written.contains("visible") && !written.contains("null"));
    assert_eq!(SceneFile::from_json(written.as_bytes()), Ok(scene));
}

#[test]
fn missing_references_name_the_node() {
    let dir = tempfile::tempdir().expect("Temporary folder");
    let source = dir.path().join("assets");
    write(
        &source,
        "broken.scene.json",
        br#"{ "nodes": [{ "name": "Tree", "model": "tree.glb" }] }"#,
    );
    let error = cook_dir(&source, &dir.path().join("out")).expect_err("Missing model");
    assert_eq!(error.path, "broken.scene.json");
    assert!(error.message.contains("Tree") && error.message.contains("tree.glb"));
}
