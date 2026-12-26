/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Bind groups, shader modules and render pipelines.

use std::rc::{Rc, Weak};

use crate::*;

#[derive(Clone)]
pub struct BindGroupLayout {
    pub(crate) entries: Rc<Vec<BindGroupLayoutEntry>>,
}

#[derive(Clone)]
pub struct PipelineLayout {
    pub(crate) group: Option<BindGroupLayout>,
}

#[derive(Clone)]
pub(crate) enum Resource {
    Buffer(Buffer),
    Texture(TextureView),
    Sampler(Sampler),
}

#[derive(Clone)]
pub struct BindGroup {
    #[allow(dead_code)] // Only Vulkan keeps a native bind group, others bind the entries.
    pub(crate) native: Rc<platform::BindGroup>,
    pub(crate) owner: Weak<Shared>,
    pub(crate) entries: Rc<Vec<(u32, Resource)>>,
    pub(crate) layout: BindGroupLayout,
}

pub struct ShaderModule {
    pub(crate) source: NativeSource,
    pub(crate) entries: Vec<(String, String)>,
}

#[allow(dead_code)] // Only the target backend reads its native shader representation.
pub(crate) enum NativeSource {
    Text(String),
    Glsl(Vec<(String, String)>),
    Binary(Vec<(String, Vec<u8>)>),
    SpirV(Vec<u32>),
}

impl ShaderModule {
    pub(crate) fn entry(&self, name: Option<&str>) -> &str {
        let name = name.expect("Explicit shader entry point required");
        &self
            .entries
            .iter()
            .find(|(original, _)| original == name)
            .expect("Unknown shader entry point")
            .1
    }

    #[cfg(any(target_os = "macos", target_os = "ios", test))]
    pub(crate) fn binary(&self, name: Option<&str>) -> Option<&[u8]> {
        let NativeSource::Binary(binaries) = &self.source else {
            return None;
        };
        let entry = self.entry(name);
        binaries
            .iter()
            .find(|(name, _)| name == entry)
            .or_else(|| binaries.iter().find(|(name, _)| name.is_empty()))
            .map(|(_, bytes)| bytes.as_slice())
    }

    #[cfg(target_os = "windows")]
    pub(crate) fn binary_for(&self, backend: &str, name: Option<&str>) -> Option<&[u8]> {
        let NativeSource::Binary(binaries) = &self.source else {
            return None;
        };
        let entry = self.entry(name);
        let qualified = format!("{backend}:{entry}");
        binaries
            .iter()
            .find(|(name, _)| name == &qualified)
            .or_else(|| binaries.iter().find(|(name, _)| name == entry))
            .or_else(|| binaries.iter().find(|(name, _)| name.is_empty()))
            .map(|(_, bytes)| bytes.as_slice())
    }
}

#[derive(Clone)]
pub struct RenderPipeline {
    pub(crate) native: Rc<platform::Pipeline>,
    pub(crate) layout: PipelineLayout,
    pub(crate) vertex: Option<VertexLayout>,
    pub(crate) format: TextureFormat,
    pub(crate) depth: bool,
    pub(crate) owner: Weak<Shared>,
}

#[derive(Clone, Copy)]
pub(crate) struct VertexLayout {
    pub(crate) stride: u64,
    pub(crate) last_stride: u64,
    pub(crate) step_mode: VertexStepMode,
}
