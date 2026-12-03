# Audit: texture stage states, texture ops, formats, samplers

This is the original investigation. See the [current plan tracker](../README.md#graphics-compatibility-plan) for implementation and verification status.

Scope: v86disp `d3d.rs` caps and formats, and the page's `state.ts`, `pipeline.ts`, `context.ts`, `formats.ts`, `surfaces.ts`, `backends/webgpu/{shader,backend}.ts` and `backends/webgl/{shader,backend}.ts`.
Paths below are relative to `apps/web/bastiaan/`. `WGSL` means `web/src/gpu/d3d/backends/webgpu/shader.ts` and `GLSL` means `web/src/gpu/d3d/backends/webgl/shader.ts`.
Already-known items (colour key alpha, peFlags, WRAP0-7, DECALMASK/MODULATEMASK) are not repeated here.

**WGSL vs GLSL:** the two fragment pipelines match line for line: the same argument() and operation() functions, the same coords() bump and projection logic, the same cascade loop, and the same texgen. The only differences are the backend-required ones:
- GLSL swizzles BGRA textures with `rgba()` (GLSL:371), which the `rgba` bit gates (pipeline.ts:328).
- WebGL anisotropy depends on `EXT_texture_filter_anisotropic` (webgl/backend.ts:489).

I found no semantic difference between the two shaders.

## Key evidence for finding 1 (DX8/9 filter enumerants)
- `d3dtypes.h` (DX7): D3DTFG_POINT=1, LINEAR=2, FLATCUBIC=3, GAUSSIANCUBIC=4, ANISOTROPIC=5; D3DTFN_POINT=1, LINEAR=2, ANISOTROPIC=3; **D3DTFP_NONE=1, POINT=2, LINEAR=3**.
- DX8/9 D3DTEXTUREFILTERTYPE: **D3DTEXF_NONE=0, POINT=1, LINEAR=2, ANISOTROPIC=3**, FLATCUBIC=4, GAUSSIANCUBIC=5.
- The recorded captures `web/test/gpu/d3d/captures/d3d8-stencil.json.gz` and `d3d9-stream-offset.json.gz` hold stage 0/1 `MIPFILTER = 0` in their context state. `State`'s constructor sets 1 (state.ts:244), and the D3DTFP enumeration has no 0, so the DX8 and DX9 runtimes send D3DTEXF values to this driver unmapped.
- `D3DHAL_CONTEXTCREATEDATA.dwhContext` holds the runtime version on input: 3 = DX7, 4 = DX8, 5 = DX9. `context_create` (winxp-image/guest/src/bin/v86disp/d3d.rs:1068-1091) overwrites it without reading it, so the page cannot tell the two enumerations apart.
- The sampler (web/src/gpu/d3d/context.ts:472-494) reads DX7 values only.

## 1. Texture stage states

| State (value) | Documented semantics | Our handling | Verdict |
|---|---|---|---|
| TEXTUREMAP (0, DDI only) | Texture handle of the stage | `context.ts` looks it up. A null texture, a texture that is the render target, or a non-texture surface becomes null | OK, but see 2.x "no texture" |
| COLOROP (1) | D3DTEXTUREOP. Defaults: stage 0 MODULATE, others DISABLE. A DISABLE ends the cascade | state.ts:230 defaults. pipeline.ts:311 breaks at DISABLE or 0. WGSL:407 / GLSL:393 loop over `count` | OK |
| COLORARG1/2 (2,3) | D3DTA, defaults TEXTURE / CURRENT | pipeline.ts:324 packs 8 bits. WGSL:300-313 / GLSL:297-310 | OK, except that a stage without a texture reads TEXTURE as white (see 2.x) |
| ALPHAOP (4) | Defaults: stage 0 SELECTARG1, others DISABLE. DISABLE while COLOROP is enabled is undefined; refrast and Wine pass CURRENT alpha through | pipeline.ts:314-315 maps DISABLE to SELECTARG1(CURRENT) | OK (matches Wine utils.c:6372ff and glsl_shader.c:9890) |
| ALPHAARG1/2 (5,6) | Default TEXTURE / CURRENT. **"If no texture is set for this stage, the default argument is D3DTA_DIFFUSE"** | TEXTURE reads `tex[i]`, which is white (1,1,1,1) when the stage has no texture (WGSL:378 / GLSL:376) | **WRONG**. Input: the DX7/DX8 default stage 0 (COLOROP MODULATE, ALPHAOP SELECTARG1 TEXTURE), no texture bound, diffuse alpha 0x80, alpha blending on. D3D and Wine (`is_invalid_op` turns the op into SELECTARG1 CURRENT, utils.c:5610, 6535) give alpha 0.5. We give 1.0, so untextured translucent geometry draws opaque. Only the DX5 TEXTUREMAPBLEND path handles this (state.ts:358, pipeline.ts:317) |
| BUMPENVMAT00..11 (7-10) | Floats; the matrix of the BUMPENVMAP stage acts on the next stage | pipeline.ts:340-343 stores them per stage. WGSL:351-353 / GLSL:348-351 use stage i-1's matrix: u += M00*du + M10*dv, v += M01*du + M11*dv | OK |
| TEXCOORDINDEX (11) | Low 16 bits: the coordinate set. TCI_PASSTHRU 0, CAMERASPACENORMAL 0x10000, CAMERASPACEPOSITION 0x20000, CAMERASPACEREFLECTIONVECTOR 0x30000. Texgen only applies to untransformed vertices | pipeline.ts:318-327 packs index & 0xff and `(index>>>16)&0xff`, and sets texgen to 0 for TL vertices. WGSL:257-268 / GLSL:241-248: normal, eye position, and reflect(I,n) with I = normalize(eye) for a local viewer, else (0,0,1) | OK (R = 2(N.E)N - E with E = -I, the same as Wine's) |
| ADDRESS (12, DX6/7) | Sets U and V | state.ts:364-367 | OK |
| ADDRESSU/V (13,14) | D3DTADDRESS: WRAP 1, MIRROR 2, CLAMP 3, BORDER 4, MIRRORONCE 5 | context.ts:61-62, 482-483 map to [repeat, mirror-repeat, clamp, clamp, mirror-repeat]. WebGL: webgl/backend.ts:469-473 | OK for the claimed modes. BORDER and MIRRORONCE are IGNORABLE: the caps claim only WRAP, MIRROR, CLAMP and INDEPENDENTUV (d3d.rs:334, 489) |
| ADDRESSW (25) | DX8, default WRAP | context.ts:484 uses `|| 1` | OK |
| BORDERCOLOR (15) | Border colour for BORDER | Stored (state.ts:324-326) but never used | IGNORABLE (BORDER is not claimed) |
| MAGFILTER (16) | DX7: D3DTFG (aniso = 5). DX8/9: D3DTEXF (aniso = 3) | context.ts:475-476: 1 is nearest, anything else linear, 5 is anisotropic | DX7 OK. **WRONG for DX8/9**: D3DTEXF_ANISOTROPIC (3, claimed as MAGFANISOTROPIC 0x4000000 in caps8 `texture_filter_caps`, d3d.rs:486) gives plain bilinear. Hidden only when MINFILTER is anisotropic too |
| MINFILTER (17) | DX7 D3DTFN, DX8 D3DTEXF; both use 1/2/3 for point/linear/aniso | context.ts:475,477 | OK for both, because the values happen to coincide |
| MIPFILTER (18) | DX7 D3DTFP: NONE 1, POINT 2, LINEAR 3. DX8/9 D3DTEXF: NONE 0, POINT 1, LINEAR 2 | context.ts:478, 487, 490: `mip<=1` means no mips, 3 means linear | **WRONG for DX8/9** (all D3D8 and D3D9 apps): D3DTEXF_POINT (1) samples the base level only, so mipmaps are ignored and textures alias and shimmer. D3DTEXF_LINEAR (2) gives nearest-mip instead of trilinear. Advertised: MIPFPOINT/MIPFLINEAR 0x3_0000 and MIPMAP 0x4000 in caps8 (d3d.rs:484-486). Not caught because v86gputest d3d8/d3d9 only set mag/min (d3d8.rs:355, d3d9.rs:200) |
| MIPMAPLODBIAS (19) | Float, positive is blurrier | pipeline.ts:351 copies the float. WGSL textureSampleBias (WGSL:381-400) / GLSL texture(..., bias) (GLSL:379-386). DX6 RS 46 maps to stage 0 (state.ts:327) | OK |
| MAXMIPLEVEL (20) | The largest level that may be used (0 = top) | context.ts:480,488: lodMinClamp = min(MAXMIPLEVEL, levels-1). With no mip filter, lodMax = the same level. WebGL: TEXTURE_MIN/MAX_LOD (webgl/backend.ts:485-486) | OK |
| MAXANISOTROPY (21) | 1..MaxAnisotropy (16 claimed) | context.ts:491 clamps to 1-16. WebGPU makes all filters linear for aniso (context.ts:476-487) | OK (aniso forces trilinear even with MIPFILTER POINT: IGNORABLE) |
| BUMPENVLSCALE/LOFFSET (22,23) | L' = clamp(L*scale + offset), which multiplies the next stage's texel colour | WGSL:414-417 / GLSL:400-403 use clamp(scale + offset) with L = 1 | OK. Only V8U8 (no L channel) is advertised (d3d.rs:127, D3DFMT 60) |
| TEXTURETRANSFORMFLAGS (24) | DISABLE 0, COUNT1-4, PROJECTED 256: divide by the last element of the count | pipeline.ts:320,327. WGSL:266 / GLSL:248 multiply by texMat[stage] (row-vector convention matches). coords() divides by tc[count-1] (WGSL:350 / GLSL:347); TL vertices still divide | OK. COUNT1 leaves v as the matrix output instead of the D3D behaviour: IGNORABLE |
| Coordinate padding | A missing component after the last one is 1, the rest 0 (Wine compute_texture_matrix) | WGSL:128-138 / GLSL:110ff | OK |
| COLORARG0/ALPHAARG0 (26,27) | Third operand of MULTIPLYADD/LERP, default CURRENT | pipeline.ts:331-332, state.ts:236-237 | OK |
| RESULTARG (28) | CURRENT or TEMP; TEMP starts at (0,0,0,0) (TSSARGTEMP claimed, 0x400 at d3d.rs:463) | pipeline.ts:333. WGSL:406,427 / GLSL:392,413 | OK |

## 2. D3DTEXTUREOP and D3DTA

Every stage result is clamped to [0,1] (WGSL:425 / GLSL:411). That matches the reference rasterizer and Wine's per-op clamp().

| Op / arg | Formula (DX8 SDK, Wine glsl_shader.c ~9380-9520) | Ours (WGSL:315-341 / GLSL:312-338) | Verdict |
|---|---|---|---|
| DISABLE 1 | Ends the cascade at COLOROP; at stage 0 the output is diffuse | pipeline.ts:311; `current` starts as diffuse (WGSL:405) | OK |
| SELECTARG1/2 | a / b | same | OK |
| MODULATE / 2X / 4X | a*b, *2, *4 | same | OK |
| ADD | a+b | same | OK |
| ADDSIGNED | a+b-0.5 | same | OK |
| ADDSIGNED2X | (a+b-0.5)*2 | same | OK |
| SUBTRACT | a-b | same | OK |
| ADDSMOOTH | a+b-a*b | same | OK |
| BLENDDIFFUSEALPHA / TEXTUREALPHA / FACTORALPHA / CURRENTALPHA | a*alpha + b*(1-alpha), with the diffuse, this stage's texture, TFACTOR or current alpha | mix(b,a,alpha) | OK |
| BLENDTEXTUREALPHAPM | a + b*(1-texture alpha) | same | OK |
| PREMODULATE 17 | Modulate with the next stage's texture | Treated as SELECTARG1 | IGNORABLE: removed from the caps (d3d.rs:426, 506) |
| MODULATEALPHA_ADDCOLOR | a.rgb + a.a*b.rgb (colour only) | same | OK |
| MODULATECOLOR_ADDALPHA | a.rgb*b.rgb + a.a | same | OK |
| MODULATEINVALPHA_ADDCOLOR | (1-a.a)*b.rgb + a.rgb | same | OK |
| MODULATEINVCOLOR_ADDALPHA | (1-a.rgb)*b.rgb + a.a | same | OK |
| BUMPENVMAP 22 | Perturbs the next stage's (u,v) by M*(du,dv). The stage itself produces no colour or alpha. With PROJECTED, only the static coordinate is divided | The stage is skipped (WGSL:411 / GLSL:397). The offset goes into coords() after the divide | OK (Wine skips the alpha op of a bump stage too, glsl_shader.c:9904) |
| BUMPENVMAPLUMINANCE 23 | The same, and the next texel's rgb *= clamp(L*scale + offset) | L = 1 | OK (only V8U8 is advertised) |
| DOTPRODUCT3 24 | 4*dot(a-0.5, b-0.5) saturated, replicated to every channel including alpha | WGSL:336,425 / GLSL:333,411 | OK |
| MULTIPLYADD 25 | arg0 + arg1*arg2 | a0 + a*b | OK |
| LERP 26 | arg0*arg1 + (1-arg0)*arg2 | same | OK |
| D3DTA_DIFFUSE/CURRENT/TFACTOR/SPECULAR/TEMP | CURRENT in stage 0 = diffuse; TEMP starts at 0 | WGSL:300-313 | OK |
| D3DTA_TEXTURE with no texture on the stage | ALPHAARG1 docs: "if no texture is set ... D3DTA_DIFFUSE". Wine replaces any op that reads TEXTURE on a textureless stage with SELECTARG1(CURRENT), for colour and alpha alike | Reads white (1,1,1,1) | **WRONG** (see ALPHAARG1 row). The colour side is usually harmless with MODULATE, but SELECTARG1(TEXTURE) colour gives white instead of diffuse/current |
| D3DTA_COMPLEMENT / ALPHAREPLICATE | 1-x; x.aaaa (the order commutes) | WGSL:310-311 | OK |

## 3. Pixel formats

Formats are advertised in `TEXTURE_PIXEL_FORMATS`, `Z_PIXEL_FORMATS` and `D3D_FORMATS` (d3d.rs:96-189). Decoding is in web/src/gpu/d3d/formats.ts. GPU formats come from surfaces.ts:146-154: bgra8unorm, rg8snorm, bc1/2/3, or depth*. In WebGL, everything except bc*, rg8snorm and depth is RGBA8 with a BGRA swizzle.

| Format | Layout / semantics | Decode (formats.ts) | GPU | Verdict |
|---|---|---|---|---|
| R5G6B5 (DX8 23) | r 0xF800, g 0x07E0, b 0x1F; alpha 1 | :87-89, bit replication | bgra8 / RGBA8 | OK |
| X1R5G5B5 (24) | X bit ignored, alpha 1 | :90-94 | same | OK |
| A1R5G5B5 (25) | 1-bit alpha 0x8000 | :93 | same | OK |
| A4R4G4B4 (26) | Nibbles A, R, G, B | :95-97, *17 | same | OK |
| X8R8G8B8 / A8R8G8B8 (22/21) | BGRA in memory | :217-225 copies rows; XRGB alpha set to 0xFF | same | OK |
| P8 (41) | Index into a PALETTEENTRY table (R, G, B, flags) | context.ts:201-203 converts to BGRA; :84-86 | same | OK (peFlags is known) |
| L8 (50) | (L, L, L, 1) | :103-105 | same | OK |
| A8L8 (51) | Low byte L, high byte A | :106-109 | same | OK |
| A8 (28, DX8 only) | (0, 0, 0, A) | :110-112 | same | OK |
| V8U8 (60 / DDPF_BUMPDUDV) | Signed U low byte, V high byte | decodeV8U8 copies bytes; rg8snorm; WebGL RG8_SNORM with gl.BYTE (webgl/backend.ts:170-172) | rg8snorm | OK. -128 maps to -1.0 rather than -128/127: IGNORABLE. DX8 format op lacks D3DFORMAT_OP_BUMPMAP (a DX9 DDI bit, d3d.rs:177): IGNORABLE for DX8.1 |
| DXT1 | c0 > c1: 4 colours; else 3 colours + transparent black (0,0,0,0) | :146-163, 174-175 | bc1-rgba-unorm when the base is a multiple of 4 (surfaces.ts:150, 166) | OK, including 1-bit alpha |
| DXT2/DXT3 | Explicit 4-bit alpha, low nibble first. Colours always 4-colour mode. DXT2 is premultiplied and sampled as stored | :177-178; fourColors for every non-DXT1 | bc2 | OK (like hardware and Wine) |
| DXT4/DXT5 | Interpolated alpha: 8-step when a0 > a1, else 6-step + 0 + 255; 48-bit indices | :179-190 | bc3 | OK |
| DXT pitch / small mips | Linear blocks, ceil(w/4)*ceil(h/4) | formats.ts:73; webgpu/backend.ts:151-159 writes whole blocks; WebGL compressedTexSubImage2D at full level size | | OK |
| Colour key on DXT | | The key is ignored on both paths | IGNORABLE (rare) |
| Cube faces / mips | Face-major levels, +X first | `surfaces.ts` | 6-layer / CUBE_MAP, bound at any of the eight stages | OK, tested at stage 7 in `render.spec.ts` and the XP Direct3D 8 conformance case |
| Render targets (565, X1555, A1555, 4444, X888, A888) | | Render to BGRA8; encode() (:252-281) packs with truncation | | OK |
| Z16 (80 / DDPF 16) | | depth16unorm / DEPTH_COMPONENT16 | | OK |
| Z24X8 (77 / 32-bit mask 0xFFFFFF00) | | depth24plus / DEPTH_COMPONENT24 | | OK |
| Z24S8 (75 / 32-bit + 8 stencil) | | depth24plus-stencil8 / DEPTH24_STENCIL8. Stencil only on this format (formats.ts:35, context.ts:504-520); masks and ref & 255 | | OK. The GPU depth never reaches VRAM, so a DX7 app that locks the Z buffer reads stale data: IGNORABLE (DX8 D16/D24 are not lockable) |

R3G3B2, A8R3G3B2, X4R4G4B4, L6V5U5, X8L8V8U8, D32, D15S1 and D16_LOCKABLE are not advertised.

## 4. Samplers (context.ts:472-494; WebGL webgl/backend.ts:464-491)

| Item | Ours | Verdict |
|---|---|---|
| Point/linear min/mag | context.ts:476-477, the same mapping in WebGL | OK (DX7). DX8 MAG aniso is WRONG, see above |
| Anisotropic | DX7 TFN 3 / TFG 5. WebGPU and WebGL force linear | OK. FLATCUBIC/GAUSSIANCUBIC are not claimed (0x08000000 and 0x10000000 absent): IGNORABLE |
| Mip none/point/linear | DX7 values only | **WRONG for DX8/9**, see MIPFILTER |
| LOD bias | Shader bias | OK |
| MAXMIPLEVEL | lodMinClamp | OK |
| Non-mipmapped textures | levels = 1, so base 0 | OK |
| BORDER / BORDERCOLOR | Clamp to edge; colour ignored | IGNORABLE (not claimed; WebGPU has no border) |
| MIRRORONCE | mirror-repeat | IGNORABLE (D3DPTADDRESSCAPS_MIRRORONCE 0x20 not claimed) |
| WGSL vs GLSL | The same descriptor feeds both backends | No difference |

## Sources
- https://learn.microsoft.com/en-us/windows/win32/direct3d9/d3dtexturestagestatetype (ALPHAARG1 "no texture → DIFFUSE", defaults)
- https://learn.microsoft.com/en-us/windows/win32/direct3d9/d3dtextureop
- https://learn.microsoft.com/en-us/windows/win32/direct3d9/d3dta
- https://learn.microsoft.com/en-us/windows/win32/direct3d9/d3dtexturefiltertype (D3DTEXF values)
- https://learn.microsoft.com/en-us/windows/win32/direct3d9/d3dtexturetransformflags
- https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/d3dhal/ns-d3dhal-_d3dhal_contextcreatedata (dwhContext input = runtime version 3/4/5)
- https://learn.microsoft.com/en-us/windows/win32/direct3d9/opaque-and-1-bit-alpha-textures (DXT1 modes)
- DX7 d3dtypes.h (D3DTFG/D3DTFN/D3DTFP values; copy in the scratchpad)
- Wine wined3d: https://github.com/wine-mirror/wine/blob/wine-9.0/dlls/wined3d/utils.c (is_invalid_op :5610, wined3d_ffp_get_fs_settings :6372-6560), https://github.com/wine-mirror/wine/blob/wine-9.0/dlls/wined3d/glsl_shader.c (ffp args :9295, ops :9380-9520, bump :9808-9845, cascade :9862-9910)
- Recorded captures web/test/gpu/d3d/captures/d3d8-stencil.json.gz and d3d9-stream-offset.json.gz (MIPFILTER = 0 sent by the DX8/9 runtimes)
