/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! A small glTF 2.0 reader for static models: `.glb` and `.gltf` with embedded, data URI or
//! external buffers, triangle meshes, base color materials with `KHR_materials_unlit`, the node
//! tree and the `extras` of nodes as gameplay values. Embedded images are written next to the
//! cooked model.

use std::collections::HashMap;

use base64::Engine;
use serde_json::Value;

use super::Cooker;
use super::scene::json_props;
use crate::format::{CookedMaterial, CookedModel, CookedModelNode, CookedPrimitive};
use crate::material::AlphaMode;
use crate::math::{Color, Quat, Vec3, vec3};
use crate::render::Vertex;

const GLB_MAGIC: &[u8] = b"glTF";
const CHUNK_JSON: u32 = 0x4E4F_534A;
const CHUNK_BIN: u32 = 0x004E_4942;
const MODE_TRIANGLES: u64 = 4;
const FILTER_NEAREST: u64 = 9728;

fn u32_at(bytes: &[u8], offset: usize) -> Result<u32, String> {
    bytes
        .get(offset..offset + 4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .ok_or_else(|| "the GLB file is cut off".to_string())
}

/// The JSON and the binary chunk of a `.glb` file, or the JSON of a `.gltf` file.
fn parse_container(bytes: &[u8]) -> Result<(Value, Option<Vec<u8>>), String> {
    if !bytes.starts_with(GLB_MAGIC) {
        return serde_json::from_slice(bytes)
            .map(|json| (json, None))
            .map_err(|e| e.to_string());
    }
    if u32_at(bytes, 4)? != 2 {
        return Err("only glTF 2.0 is supported".to_string());
    }
    let (mut json, mut bin, mut offset) = (None, None, 12);
    while offset + 8 <= bytes.len() {
        let length = u32_at(bytes, offset)? as usize;
        let kind = u32_at(bytes, offset + 4)?;
        let data = bytes
            .get(offset + 8..offset + 8 + length)
            .ok_or("a GLB chunk is cut off")?;
        match kind {
            CHUNK_JSON => json = Some(serde_json::from_slice(data).map_err(|e| e.to_string())?),
            CHUNK_BIN => bin = Some(data.to_vec()),
            _ => {}
        }
        offset += 8 + length.next_multiple_of(4);
    }
    Ok((json.ok_or("the GLB file has no JSON chunk")?, bin))
}

fn data_uri(uri: &str) -> Option<Result<Vec<u8>, String>> {
    let data = uri.strip_prefix("data:")?;
    let (_, encoded) = data.split_once(";base64,")?;
    Some(
        base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .map_err(|e| e.to_string()),
    )
}

fn index(value: &Value) -> Option<usize> {
    value.as_u64().map(|i| i as usize)
}

fn floats<const N: usize>(value: &Value) -> Option<[f32; N]> {
    let array = value.as_array()?;
    (array.len() == N).then(|| std::array::from_fn(|i| array[i].as_f64().unwrap_or(0.0) as f32))
}

fn linear_color(rgba: [f32; 4]) -> Color {
    let [r, g, b] = [rgba[0], rgba[1], rgba[2]].map(|c| image::linear_to_srgb(c.clamp(0.0, 1.0)));
    Color::rgba(r, g, b, (rgba[3].clamp(0.0, 1.0) * 255.0).round() as u8)
}

struct Reader<'a> {
    cooker: &'a Cooker<'a>,
    path: &'a str,
    json: Value,
    buffers: Vec<Vec<u8>>,
    images: HashMap<usize, String>,
}

impl Reader<'_> {
    fn array(&self, name: &str) -> &[Value] {
        self.json[name].as_array().map_or(&[], Vec::as_slice)
    }

    fn item(&self, name: &str, index: usize) -> Result<&Value, String> {
        self.array(name)
            .get(index)
            .ok_or_else(|| format!("{name} {index} does not exist"))
    }

    fn buffer_view(&self, index: usize) -> Result<(&[u8], usize), String> {
        let view = self.item("bufferViews", index)?;
        let buffer = self
            .buffers
            .get(view["buffer"].as_u64().unwrap_or(0) as usize)
            .ok_or("missing buffer")?;
        let start = view["byteOffset"].as_u64().unwrap_or(0) as usize;
        let length = view["byteLength"]
            .as_u64()
            .ok_or("bufferView without byteLength")? as usize;
        let data = buffer
            .get(start..start + length)
            .ok_or("a bufferView is outside its buffer")?;
        Ok((data, view["byteStride"].as_u64().unwrap_or(0) as usize))
    }

    /// The values of an accessor as floats, normalized integers from 0 to 1 or -1 to 1.
    fn accessor(&self, index: usize) -> Result<(Vec<f32>, usize), String> {
        let accessor = self.item("accessors", index)?;
        if accessor.get("sparse").is_some() {
            return Err("sparse accessors are not supported".to_string());
        }
        let count = accessor["count"].as_u64().ok_or("accessor without count")? as usize;
        let components = match accessor["type"].as_str() {
            Some("SCALAR") => 1,
            Some("VEC2") => 2,
            Some("VEC3") => 3,
            Some("VEC4") => 4,
            other => return Err(format!("unsupported accessor type {other:?}")),
        };
        let kind = accessor["componentType"].as_u64().unwrap_or(0);
        let size = match kind {
            5120 | 5121 => 1,
            5122 | 5123 => 2,
            5125 | 5126 => 4,
            _ => return Err(format!("unsupported component type {kind}")),
        };
        let Some(view) = index_of(accessor, "bufferView") else {
            return Ok((vec![0.0; count * components], components));
        };
        let (data, stride) = self.buffer_view(view)?;
        let stride = if stride == 0 {
            size * components
        } else {
            stride
        };
        let offset = accessor["byteOffset"].as_u64().unwrap_or(0) as usize;
        let normalized = accessor["normalized"].as_bool().unwrap_or(false);
        let mut values = Vec::with_capacity(count * components);
        for element in 0..count {
            for component in 0..components {
                let at = offset + element * stride + component * size;
                let bytes = data
                    .get(at..at + size)
                    .ok_or("an accessor is outside its bufferView")?;
                let value = match kind {
                    5120 => {
                        let v = f32::from(bytes[0] as i8);
                        if normalized { (v / 127.0).max(-1.0) } else { v }
                    }
                    5121 => {
                        let v = f32::from(bytes[0]);
                        if normalized { v / 255.0 } else { v }
                    }
                    5122 => {
                        let v = f32::from(i16::from_le_bytes([bytes[0], bytes[1]]));
                        if normalized {
                            (v / 32767.0).max(-1.0)
                        } else {
                            v
                        }
                    }
                    5123 => {
                        let v = f32::from(u16::from_le_bytes([bytes[0], bytes[1]]));
                        if normalized { v / 65535.0 } else { v }
                    }
                    5125 => u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as f32,
                    _ => f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
                };
                values.push(value);
            }
        }
        Ok((values, components))
    }

    fn indices(&self, index: usize) -> Result<Vec<u32>, String> {
        let accessor = self.item("accessors", index)?;
        let (values, _) = self.accessor(index)?;
        // Large u32 indices lose precision as floats, so read those again exactly
        if accessor["componentType"].as_u64() == Some(5125) {
            let count = values.len();
            let view = index_of(accessor, "bufferView").ok_or("indices without bufferView")?;
            let (data, _) = self.buffer_view(view)?;
            let offset = accessor["byteOffset"].as_u64().unwrap_or(0) as usize;
            return (0..count)
                .map(|i| u32_at(data, offset + i * 4))
                .collect::<Result<_, _>>();
        }
        Ok(values.into_iter().map(|v| v as u32).collect())
    }

    /// The asset path of an image, written next to the model when it is embedded.
    fn image(&mut self, index: usize) -> Result<String, String> {
        if let Some(path) = self.images.get(&index) {
            return Ok(path.clone());
        }
        let image = self.item("images", index)?.clone();
        let path = match image["uri"].as_str() {
            Some(uri) => match data_uri(uri) {
                Some(bytes) => self.write_image(index, &bytes?)?,
                None => self.cooker.resolve(self.path, uri)?,
            },
            None => {
                let view =
                    index_of(&image, "bufferView").ok_or("image without uri or bufferView")?;
                let bytes = self.buffer_view(view)?.0.to_vec();
                self.write_image(index, &bytes)?
            }
        };
        self.images.insert(index, path.clone());
        Ok(path)
    }

    fn write_image(&self, index: usize, bytes: &[u8]) -> Result<String, String> {
        let extension = if bytes.starts_with(&[0xFF, 0xD8]) {
            "jpg"
        } else {
            "png"
        };
        let path = format!("{}.{index}.{extension}", self.path);
        self.cooker.write(&path, bytes)?;
        Ok(path)
    }

    fn material(&mut self, material: &Value) -> Result<CookedMaterial, String> {
        let pbr = &material["pbrMetallicRoughness"];
        let (texture, pixelated) = match index_of(&pbr["baseColorTexture"], "index") {
            Some(texture) => {
                let texture = self.item("textures", texture)?.clone();
                let pixelated = index_of(&texture, "sampler")
                    .and_then(|sampler| self.array("samplers").get(sampler))
                    .is_some_and(|sampler| sampler["magFilter"].as_u64() == Some(FILTER_NEAREST));
                let source = index_of(&texture, "source").ok_or("texture without source")?;
                (Some(self.image(source)?), pixelated)
            }
            None => (None, false),
        };
        Ok(CookedMaterial {
            lit: material["extensions"].get("KHR_materials_unlit").is_none(),
            color: linear_color(floats(&pbr["baseColorFactor"]).unwrap_or([1.0; 4])),
            texture,
            pixelated,
            alpha: match material["alphaMode"].as_str() {
                Some("MASK") => AlphaMode::Cutout,
                Some("BLEND") => AlphaMode::Blend,
                _ => AlphaMode::Opaque,
            },
            double_sided: material["doubleSided"].as_bool().unwrap_or(false),
            ..CookedMaterial::default()
        })
    }

    fn primitive(&self, primitive: &Value, material: u32) -> Result<CookedPrimitive, String> {
        if primitive["mode"].as_u64().unwrap_or(MODE_TRIANGLES) != MODE_TRIANGLES {
            return Err("only triangle meshes are supported".to_string());
        }
        let attributes = &primitive["attributes"];
        let position = index_of(attributes, "POSITION").ok_or("primitive without POSITION")?;
        let (positions, _) = self.accessor(position)?;
        let count = positions.len() / 3;
        let attribute = |name: &str| {
            index_of(attributes, name)
                .map(|accessor| self.accessor(accessor))
                .transpose()
        };
        let normals = attribute("NORMAL")?;
        let uvs = attribute("TEXCOORD_0")?;
        let colors = attribute("COLOR_0")?;
        let indices = match index_of(primitive, "indices") {
            Some(accessor) => self.indices(accessor)?,
            None => (0..count as u32).collect(),
        };
        if indices.iter().any(|i| *i as usize >= count) {
            return Err("an index points past the vertices".to_string());
        }
        let mut vertices = (0..count)
            .map(|i| Vertex {
                position: [positions[i * 3], positions[i * 3 + 1], positions[i * 3 + 2]],
                normal: normals
                    .as_ref()
                    .map_or([0.0; 3], |(n, _)| [n[i * 3], n[i * 3 + 1], n[i * 3 + 2]]),
                color: colors.as_ref().map_or(Color::WHITE, |(c, components)| {
                    let at = i * components;
                    let alpha = if *components == 4 { c[at + 3] } else { 1.0 };
                    linear_color([c[at], c[at + 1], c[at + 2], alpha])
                }),
                uv: uvs
                    .as_ref()
                    .map_or([0.0; 2], |(uv, _)| [uv[i * 2], uv[i * 2 + 1]]),
            })
            .collect::<Vec<_>>();
        if normals.is_none() {
            smooth_normals(&mut vertices, &indices);
        }
        Ok(CookedPrimitive {
            vertices,
            indices,
            material,
        })
    }
}

fn index_of(value: &Value, name: &str) -> Option<usize> {
    index(&value[name])
}

/// Gives vertices the average normal of the triangles around them.
fn smooth_normals(vertices: &mut [Vertex], indices: &[u32]) {
    let mut sums = vec![Vec3::ZERO; vertices.len()];
    for triangle in indices.as_chunks::<3>().0 {
        let [a, b, c] = [0, 1, 2].map(|i| Vec3::from(vertices[triangle[i] as usize].position));
        let normal = (b - a).cross(c - a);
        for i in triangle {
            sums[*i as usize] += normal;
        }
    }
    for (vertex, sum) in vertices.iter_mut().zip(sums) {
        vertex.normal = if sum.length() > 0.0 {
            sum.normalize()
        } else {
            Vec3::Y
        }
        .to_array();
    }
}

/// The translation, rotation and scale of a column major matrix without shear.
fn decompose(m: [f32; 16]) -> (Vec3, Quat, Vec3) {
    let columns = [0, 4, 8].map(|i| vec3(m[i], m[i + 1], m[i + 2]));
    let scale = vec3(
        columns[0].length(),
        columns[1].length(),
        columns[2].length(),
    );
    let [x, y, z] =
        [0, 1, 2].map(|i| columns[i] * (1.0 / [scale.x, scale.y, scale.z][i].max(1e-12)));
    // The rotation of an orthonormal basis, after Shepperd's method
    let trace = x.x + y.y + z.z;
    let rotation = if trace > 0.0 {
        let s = (trace + 1.0).sqrt() * 2.0;
        Quat {
            x: (y.z - z.y) / s,
            y: (z.x - x.z) / s,
            z: (x.y - y.x) / s,
            w: 0.25 * s,
        }
    } else if x.x > y.y && x.x > z.z {
        let s = (1.0 + x.x - y.y - z.z).sqrt() * 2.0;
        Quat {
            x: 0.25 * s,
            y: (y.x + x.y) / s,
            z: (z.x + x.z) / s,
            w: (y.z - z.y) / s,
        }
    } else if y.y > z.z {
        let s = (1.0 + y.y - x.x - z.z).sqrt() * 2.0;
        Quat {
            x: (y.x + x.y) / s,
            y: 0.25 * s,
            z: (z.y + y.z) / s,
            w: (z.x - x.z) / s,
        }
    } else {
        let s = (1.0 + z.z - x.x - y.y).sqrt() * 2.0;
        Quat {
            x: (z.x + x.z) / s,
            y: (z.y + y.z) / s,
            z: 0.25 * s,
            w: (x.y - y.x) / s,
        }
    };
    (vec3(m[12], m[13], m[14]), rotation.normalize(), scale)
}

pub(super) fn cook_model(
    cooker: &Cooker<'_>,
    path: &str,
    bytes: &[u8],
) -> Result<CookedModel, String> {
    let (json, bin) = parse_container(bytes)?;
    let mut bin = bin;
    let buffers = json["buffers"]
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .map(|buffer| match buffer["uri"].as_str() {
            Some(uri) => match data_uri(uri) {
                Some(bytes) => bytes,
                None => cooker.read(&cooker.resolve(path, uri)?),
            },
            None => bin.take().ok_or_else(|| "a buffer has no data".to_string()),
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut reader = Reader {
        cooker,
        path,
        json,
        buffers,
        images: HashMap::new(),
    };

    let mut materials = reader
        .array("materials")
        .to_vec()
        .iter()
        .map(|material| reader.material(material))
        .collect::<Result<Vec<_>, _>>()?;
    let default_material = materials.len() as u32;
    materials.push(CookedMaterial::default());

    let meshes = reader
        .array("meshes")
        .iter()
        .map(|mesh| {
            mesh["primitives"]
                .as_array()
                .map_or(&[][..], Vec::as_slice)
                .iter()
                .map(|primitive| {
                    let material = index_of(primitive, "material")
                        .map_or(default_material, |material| material as u32);
                    reader.primitive(primitive, material)
                })
                .collect::<Result<Vec<_>, _>>()
        })
        .collect::<Result<Vec<_>, _>>()?;

    let nodes = reader
        .array("nodes")
        .iter()
        .map(|node| {
            let (translation, rotation, scale) =
                match floats::<16>(&node["matrix"]) {
                    Some(matrix) => decompose(matrix),
                    None => (
                        floats::<3>(&node["translation"]).map_or(Vec3::ZERO, Vec3::from),
                        floats::<4>(&node["rotation"])
                            .map_or(Quat::IDENTITY, |[x, y, z, w]| Quat { x, y, z, w }),
                        floats::<3>(&node["scale"]).map_or(Vec3::ONE, Vec3::from),
                    ),
                };
            Ok(CookedModelNode {
                name: node["name"].as_str().unwrap_or_default().to_string(),
                props: node["extras"]
                    .as_object()
                    .map(|extras| json_props(extras.iter()))
                    .transpose()?
                    .unwrap_or_default(),
                translation,
                rotation,
                scale,
                mesh: index_of(node, "mesh").map(|mesh| mesh as u32),
                children: node["children"]
                    .as_array()
                    .map_or(&[][..], Vec::as_slice)
                    .iter()
                    .filter_map(index)
                    .map(|child| child as u32)
                    .collect(),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    if nodes
        .iter()
        .any(|node| node.mesh.is_some_and(|mesh| mesh as usize >= meshes.len()))
    {
        return Err("a node points to a mesh that does not exist".to_string());
    }

    let scene = index(&reader.json["scene"]).unwrap_or(0);
    let roots = match reader.array("scenes").get(scene) {
        Some(scene) => scene["nodes"]
            .as_array()
            .map_or(&[][..], Vec::as_slice)
            .iter()
            .filter_map(index)
            .map(|node| node as u32)
            .collect(),
        // Without scenes every node that is no child is a root
        None => (0..nodes.len() as u32)
            .filter(|i| !nodes.iter().any(|node| node.children.contains(i)))
            .collect(),
    };
    Ok(CookedModel {
        materials,
        meshes,
        nodes,
        roots,
    })
}
