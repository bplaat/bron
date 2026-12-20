/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use naga::back::glsl;
use naga::{ArraySize, Handle, Module, ScalarKind, Type, TypeInner};

use crate::Result;

pub(super) fn compile(source: &str, module: &Module, es: bool) -> Result<String> {
    let source = lower_storage(source, module)?;
    let module =
        naga::front::wgsl::parse_str(&source).map_err(|error| error.emit_to_string(&source))?;
    let info = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::empty(),
    )
    .validate(&module)
    .map_err(|error| error.emit_to_string(&source))?;
    let options = glsl::Options {
        version: if es {
            glsl::Version::new_gles(300)
        } else {
            glsl::Version::Desktop(330)
        },
        ..Default::default()
    };
    let mut output = String::new();
    for entry in &module.entry_points {
        let pipeline = glsl::PipelineOptions {
            shader_stage: entry.stage,
            entry_point: entry.name.clone(),
            multiview: None,
        };
        let mut shader = String::new();
        let reflection = glsl::Writer::new(
            &mut shader,
            &module,
            &info,
            &options,
            &pipeline,
            Default::default(),
        )?
        .write()?;
        // Uniform blocks and normal samplers default to binding zero. The
        // read-only storage texture uses a separate texture unit.
        for (name, mapping) in reflection.texture_mapping {
            if module.global_variables[mapping.texture]
                .binding
                .is_some_and(|b| b.binding == 3)
            {
                shader = shader.replace(&name, "bwebgpu_storage");
            }
        }
        output.push_str(&format!("({:?}, {shader:?}),", entry.name));
    }
    Ok(output)
}

// GL 3.3 and WebGL2 have no storage buffers. Read each 32-bit word from
// an R32UI texture using the original WGSL layout, including array padding.
fn load(module: &Module, ty: Handle<Type>, offset: u32) -> Result<(String, String)> {
    let value = &module.types[ty];
    let (name, parts) = match &value.inner {
        TypeInner::Scalar(_) | TypeInner::Vector { .. } => {
            let (scalar, count) = match value.inner {
                TypeInner::Scalar(s) => (s, 1),
                TypeInner::Vector { size, scalar } => (scalar, size as u32),
                _ => unreachable!(),
            };
            let kind = match scalar.kind {
                ScalarKind::Float => "f32",
                ScalarKind::Uint => "u32",
                ScalarKind::Sint => "i32",
                _ => return Err("Unsupported GL storage scalar".into()),
            };
            let name = if count == 1 {
                kind.to_owned()
            } else {
                format!("vec{count}<{kind}>")
            };
            let parts = (0..count)
                .map(|i| format!("bitcast<{kind}>(bwebgpu_word(start + {}u))", offset / 4 + i))
                .collect::<Vec<_>>();
            (name, parts)
        }
        TypeInner::Struct { members, .. } => {
            let name = value.name.clone().ok_or("Unnamed storage struct")?;
            let parts = members
                .iter()
                .map(|member| Ok(load(module, member.ty, offset + member.offset)?.1))
                .collect::<Result<Vec<_>>>()?;
            (name, parts)
        }
        TypeInner::Array {
            base,
            size: ArraySize::Constant(count),
            stride,
        } => {
            let name = format!("array<{},{}>", load(module, *base, offset)?.0, count);
            let parts = (0..count.get())
                .map(|i| Ok(load(module, *base, offset + i * stride)?.1))
                .collect::<Result<Vec<_>>>()?;
            (name, parts)
        }
        _ => return Err("Unsupported GL storage element".into()),
    };
    let expression = format!("{name}({})", parts.join(","));
    Ok((name, expression))
}

fn lower_storage(source: &str, module: &Module) -> Result<String> {
    let Some((handle, global)) = module
        .global_variables
        .iter()
        .find(|(_, g)| g.binding.is_some_and(|b| b.binding == 3))
    else {
        return Ok(source.to_owned());
    };
    // bwebgpu stores the buffer in rows of 2048 words (gl/mod.rs STORAGE_ROW_WORDS).
    let mut helpers = String::from("
fn bwebgpu_word(i:u32) -> u32 { return textureLoad(bwebgpu_storage, vec2<i32>(vec2<u32>(i % 2048u, i / 2048u)), 0).x; }\n");
    let range = module
        .global_variables
        .get_span(handle)
        .to_range()
        .ok_or("Missing storage declaration")?;
    let mut edits = vec![(range, "var bwebgpu_storage: texture_2d<u32>;".to_string())];
    let arrays = match &module.types[global.ty].inner {
        TypeInner::Array { .. } => vec![(global.ty, 0)],
        TypeInner::Struct { members, .. } => members.iter().map(|m| (m.ty, m.offset)).collect(),
        _ => return Err("Expected storage array or struct of arrays".into()),
    };
    for (index, (ty, offset)) in arrays.iter().copied().enumerate() {
        let TypeInner::Array { base, stride, .. } = module.types[ty].inner else {
            return Err("Expected storage array".into());
        };
        let (ty, expression) = load(module, base, 0)?;
        helpers.push_str(&format!(
            "fn bwebgpu_load{index}(i:u32) -> {ty} {{ let start = {}u + i * {}u; return {expression}; }}\n",
            offset / 4, stride / 4
        ));
    }
    // Only rewrite references resolved to this global by Naga. Keeping the
    // index expression intact also handles nested accesses and shadowed names.
    use naga::Expression::{Access, AccessIndex, GlobalVariable};
    for function in module
        .functions
        .iter()
        .map(|(_, f)| f)
        .chain(module.entry_points.iter().map(|e| &e.function))
    {
        let expressions = &function.expressions;
        for (id, expression) in expressions.iter() {
            let (Access { base, .. } | AccessIndex { base, .. }) = *expression else {
                continue;
            };
            let index = match expressions[base] {
                GlobalVariable(g)
                    if g == handle
                        && matches!(module.types[global.ty].inner, TypeInner::Array { .. }) =>
                {
                    0
                }
                AccessIndex {
                    base: parent,
                    index,
                } if matches!(expressions[parent],GlobalVariable(g) if g==handle)
                    && matches!(module.types[global.ty].inner, TypeInner::Struct { .. }) =>
                {
                    index
                }
                _ => continue,
            };
            let span = expressions
                .get_span(id)
                .to_range()
                .ok_or("Missing storage access")?;
            let base = expressions
                .get_span(base)
                .to_range()
                .ok_or("Missing storage base")?;
            let bracket = source[base.end..span.end]
                .find('[')
                .ok_or("Missing storage subscript")?
                + base.end;
            edits.push((span.start..bracket + 1, format!("bwebgpu_load{index}(u32(")));
            edits.push((span.end - 1..span.end, "))".to_string()));
        }
    }
    edits.sort_unstable_by_key(|(span, _)| span.start);
    let mut result = source.to_owned();
    for (span, replacement) in edits.into_iter().rev() {
        result.replace_range(span, &replacement);
    }
    result.push_str(&helpers);
    Ok(result)
}

// MARK: Tests
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn storage_and_instance_offsets() {
        for source in [
            include_str!("../../bwebgpu/examples/blocks/src/blocks.wgsl"),
            include_str!("../../../../games/plaatcraft/src/desktop/shaders/terrain.wgsl"),
            "@group(0) @binding(3) var<storage, read> data: array<u32>;
            fn fetch_data(i:u32) -> u32 { return data [ data[i] ]; }
            @vertex fn vs_main(@builtin(instance_index) i:u32) -> @builtin(position) vec4<f32> {
                return vec4<f32>(f32(fetch_data(i)));
            }",
        ] {
            let module = naga::front::wgsl::parse_str(source).unwrap();
            for es in [true, false] {
                let shader = compile(source, &module, es).unwrap();
                assert!(shader.contains("bwebgpu_storage"));
                assert!(shader.contains("texelFetch"));
                assert!(shader.contains(if es {
                    "#version 300 es"
                } else {
                    "#version 330"
                }));
                if source.contains("instance_index") {
                    assert!(shader.contains("naga_vs_first_instance"));
                }
            }
        }
    }
}
