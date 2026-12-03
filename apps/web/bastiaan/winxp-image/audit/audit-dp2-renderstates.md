# Audit: DrawPrimitives2 operations and render states

Scope: every D3DDP2OP_* in d3dhal.h and the DX8 additions, and every D3DRENDERSTATETYPE from 0 to 255, compared with the page
(`apps/web/bastiaan/web/src/gpu/d3d/`) and the caps the guest driver claims (`winxp-image/guest/src/bin/v86disp/d3d.rs`).

Paths are shortened: `dp2.ts` = `web/src/gpu/d3d/dp2.ts`, `state.ts`, `pipeline.ts`, `context.ts`, `wgsl` =
`backends/webgpu/shader.ts`, `d3d.rs` = `winxp-image/guest/src/bin/v86disp/d3d.rs`.

Evidence from the captures: I decoded `web/test/gpu/d3d/captures/*.json.gz` with the page's own decoder (scripts in the
scratchpad `dump/` folder). Two results matter below:
- The DX6/Retained Mode block sends `5=0 128=fffffffe 6=0 128=fffffffc ... 128=0`. **XP's runtime turns WRAPU/WRAPV into
  D3DRENDERSTATE_WRAP0 itself**, so what reaches the page is WRAP0.
- DX6 `CLEAR` with `n 0`: `2a000000 03000000 604020ff 0000803f 00000000 | 1c000100 ...`. The next command (VIEWPORTINFO) starts
  right after the 16-byte header part, so **XP's DX6 path sends no spare RECT when the count is 0**, even though the WDK
  page says it should.

Verdicts: OK, WRONG, MISSING-BUT-ADVERTISED (we claim a cap for it), IGNORABLE.

## Summary of findings (most severe first)

| # | Item | Verdict | Who it hurts |
|---|------|---------|--------------|
| 1 | RS WRAP0-7 (128-135), and WRAPU/WRAPV (5/6) through WRAP0 | FIXED | WebGL2 and WebGPU interpolate across the 0/1 seam. Browser cases cover coordinate set 7 and texture transforms, and the XP cases cover legacy WRAPU and Direct3D 7 WRAP0 |
| 2 | RS COLORKEYENABLE (41) / color keyed textures | FIXED | A separate stage 0 key mask lets the color sample keep its original alpha. Browser cases cover low-alpha and mixed keyed draws |
| 3 | DP2 SETPALETTE / UPDATEPALETTE palette alpha | FIXED | Palette flags select entry alpha and palette changes flush draws already in the batch |
| 4 | DP2 WINFO (29) | FIXED | The runtime-provided W range selects W-fog for transformed vertices. The projection supplies the range when available |
| 5 | Wireframe edge flags | FIXED | Indexed triangle list, immediate fan and clipped fan respect their edge masks |
| 6 | RS DITHERENABLE (26) | CAP REMOVED | Dithering is no longer advertised by the driver |
| 7 | RS TEXTUREMAPBLEND DECALMASK (5) / MODULATEMASK (6) | CAPS REMOVED | Legacy blend masks are no longer advertised. Explicit requests still use the DECAL or MODULATE approximation |
| 8 | DP2 MULTIPLYTRANSFORM while recording a state block | VERIFIED | XP accepts the API call. The recorded block contains SETTRANSFORM only. Both backends replay the XP draw. The live multiply is tested separately |
| - | DP2 CLEAR with 0 rects | OK for what XP's DX6 path sends; risky | The WDK says a spare RECT follows when the count is 0 (D3DCLEAR_COMPUTERECTS, DX8). Our parser advances 16 bytes, which matches the DX6 capture. A DX8 `Clear(0, NULL, ...)` capture should confirm that path |

The detailed tables below record the original inspection. See the [current plan tracker](../README.md#graphics-compatibility-plan) for implementation and verification status.

## DrawPrimitives2 operations

Struct layouts were checked against d3dhal.h (Wine's copy and the WDK pages). Every op is a 4-byte D3DHAL_DP2COMMAND
(bCommand, bReserved, wPrimitiveCount/wStateCount) followed by its data. Data is not padded, except the vertices of the _IMM
ops, which start DWORD aligned.

| Op | Documented semantics / layout | Sent by | Our handling | Verdict |
|----|-------------------------------|---------|--------------|---------|
| POINTS 1 | count x D3DHAL_DP2POINTS {WORD wCount, wVStart} | DX5-7 (DX6+ runtimes for DrawPrimitive points) | dp2.ts:232-239, count x 4 bytes, points from wVStart | OK |
| INDEXEDLINELIST 2 | count x {WORD wV1, wV2}, no start vertex | DX3-5 execute buffers | dp2.ts:248-252 | OK |
| INDEXEDTRIANGLELIST 3 | 8-byte {wV1, wV2, wV3, wFlags} with edge-enable bits | DX3–5 execute buffers | `dp2.ts` decodes the wireframe edge mask | Decoder edge tests and XP execute-buffer capture |
| 4-7 | unused (RESERVED0) | never | default: Dp2Error (dp2.ts:564) | OK |
| RENDERSTATE 8 | count x {D3DRENDERSTATETYPE, DWORD/D3DVALUE}, 8 bytes | all | dp2.ts:332-339, applied or recorded, written back to lpdwRStates (host.ts:149-160) | OK |
| 9-14 | unused | never | Dp2Error | OK |
| LINELIST 15 | {WORD wVStart}, count lines from it | DX5-7 | dp2.ts:240-247 | OK |
| LINESTRIP 16 | {WORD wVStart}, count+1 vertices | DX5-7 | dp2.ts:253-260 | OK |
| INDEXEDLINESTRIP 17 | D3DHAL_DP2STARTVERTEX, then count+1 WORDs | DX5-7 | dp2.ts:261-270 | OK |
| TRIANGLELIST 18 | {WORD wVStart} | DX5-7 | dp2.ts:280-287 | OK |
| TRIANGLESTRIP 19 | {WORD wVStart}, count+2 vertices | DX5-7 | dp2.ts:303-317, odd triangles reordered so the first vertex stays the provoking one | OK |
| INDEXEDTRIANGLESTRIP 20 | STARTVERTEX then count+2 WORDs | DX5-7 | dp2.ts:303-317 | OK |
| TRIANGLEFAN 21 | {WORD wVStart} | DX5-7 | dp2.ts:303-317; flat shading uses vertex i+1, as D3D does for fans | OK |
| INDEXEDTRIANGLEFAN 22 | STARTVERTEX then count+2 WORDs | DX5-7 | dp2.ts:303-317 | OK |
| TRIANGLEFAN_IMM 23 | Edge mask followed by DWORD-aligned immediate vertices | DX5–7 | `dp2.ts` aligns against the guest command address and passes the mask to the wireframe fan | Decoder test and XP DX7 immediate fan |
| LINELIST_IMM 24 | count lines, 2*count vertices DWORD aligned | DX5-7 | dp2.ts:318-331 | OK |
| TEXTURESTAGESTATE 25 | count x {WORD wStage, WORD TSState, DWORD dwValue}; TSState 0 = D3DTSS_TEXTUREMAP | DX6-8 | dp2.ts:340-344, state.ts:361-371 | OK |
| INDEXEDTRIANGLELIST2 26 | STARTVERTEX then count x 3 WORDs | DX6-7 | dp2.ts:294-302 | OK |
| INDEXEDLINELIST2 27 | STARTVERTEX then count x 2 WORDs | DX6-7 | dp2.ts:271-279 | OK |
| VIEWPORTINFO 28 | {dwX, dwY, dwWidth, dwHeight} | all | dp2.ts:345-349; viewport and scissor, context.ts:366-376 / 464-467 | OK |
| WINFO 29 | W range for transformed depth and fog | DX6–8 DDI | `dp2.ts` stores the range and `pipeline.ts` reads it for transformed W-fog | Uniform WINFO test and browser W-fog cases |
| SETPALETTE 30 | Palette handle, flags and surface handle | DX5–7 | `context.ts` flushes queued draws, sets the palette and applies DDRAWIPAL_ALPHA | Palette flags and mid-batch update unit tests |
| UPDATEPALETTE 31 | Palette range followed by entries | DX5–7 | `context.ts` stores peFlags and invalidates affected texture uploads | Unit tests and XP DX6 palette changes |
| ZRANGE 32 | {dvMinZ, dvMaxZ} | DX7-8 (T&L) | dp2.ts:354-357, used for untransformed draws only, context.ts:452 | OK |
| SETMATERIAL 33 | D3DMATERIAL7 (17 dwords) | DX7-8 | dp2.ts:358-362 | OK |
| SETLIGHT 34 | {dwIndex, dwDataType: ENABLE 0 / DISABLE 1 / DATA 2}, DATA followed by D3DLIGHT7 (26 dwords) | DX7-8 | dp2.ts:363-378 | OK |
| CREATELIGHT 35 | {dwIndex} | DX7-8 | dp2.ts:379-382 skipped; lights are made on first use (state.ts:393-400) | OK |
| SETTRANSFORM 36 | {D3DTRANSFORMSTATETYPE, D3DMATRIX}, 68 bytes; DX8 world matrices 256+n | DX7-8 (T&L) | dp2.ts:383-387; 256-259 mapped to 1,4,5,6 (state.ts:167). Indexed blending (260+) isn't claimed | OK |
| EXT 37 | extension, unused by the runtime | never | Dp2Error | OK |
| TEXBLT 38 | {dwDDDestSurface, dwDDSrcSurface, POINT pDest, RECTL rSrc, dwFlags}, 36 bytes; src 0 = preload | DX7-8 | dp2.ts:495-506, context.ts:609-643 (src 0 does nothing) | OK |
| STATESET 39 | {dwOperation, dwParam, sbType}, 12 bytes; BEGIN 0, END 1, DELETE 2, EXECUTE 3, CAPTURE 4, CREATE 5 (DX8) | DX7-8 | dp2.ts:507-534; recording stores without applying, EXECUTE applies and writes back render states | OK. PIXEL_RS has no EDGEANTIALIAS (40), which is harmless |
| SETPRIORITY 40 | {dwDDSurface, dwPriority}, for driver-managed textures | DX7-8 | dp2.ts:535-539 skipped | IGNORABLE (no driver texture management) |
| SETRENDERTARGET 41 | {hRenderTarget, hZBuffer} | DX7-8 | dp2.ts:540-543 | OK |
| CLEAR 42 | {dwFlags, dwFillColor, dvFillDepth, dwFillStencil} + count RECTs. The WDK says that with count 0 there is still room for one RECT | DX7-8 | dp2.ts:544-550, advances 16 + count*16; context.ts:562-605 clips to the viewport | OK for XP's DX6 path (the capture shows no spare RECT). Not verified for the DX8 D3DCLEAR_COMPUTERECTS (0x8) case with 0 rects |
| SETTEXLOD 43 | {dwDDSurface, dwLOD}, driver-managed textures | DX7-8 | skipped | IGNORABLE |
| SETCLIPPLANE 44 | {dwIndex, plane[4]}, 20 bytes, world space | DX7-8 | dp2.ts:490-494; wgsl clips in world space, not for TL | OK |
| CREATEVERTEXSHADER 45 | {dwHandle, dwDeclSize, dwCodeSize} + decl + code | DX8 | dp2.ts:395-404 | OK |
| DELETEVERTEXSHADER 46 / SETVERTEXSHADER 47 | {dwHandle} | DX8 | dp2.ts:405-412 | OK |
| SETVERTEXSHADERCONST 48 | {dwRegister, dwCount} + dwCount*16 bytes | DX8 | dp2.ts:413-422 skipped | IGNORABLE (shader version 0.0) |
| SETSTREAMSOURCE 49 | {dwStream, dwVBHandle, dwStride} | DX8 (DX9 runtime drops the offset) | dp2.ts:436-439 | OK |
| SETSTREAMSOURCEUM 50 | {dwStream, dwStride}, user memory vertices = lpVertices + dwVertexOffset | DX8 | dp2.ts:440-443; d3d.rs:1155-1167 adds dwVertexOffset | OK |
| SETINDICES 51 | {dwVBHandle, dwStride} | DX8 | dp2.ts:444-447 | OK |
| DRAWPRIMITIVE 52 | {primType, VStart, PrimitiveCount} | DX8 | dp2.ts:448-453 | OK |
| DRAWINDEXEDPRIMITIVE 53 | {primType, INT BaseVertexIndex, MinIndex, NumVertices, StartIndex, PrimitiveCount}, 24 bytes | DX8 | dp2.ts:459-472 | OK |
| CREATEPIXELSHADER 54 | {dwHandle, dwCodeSize} + code | DX8 | skipped | IGNORABLE |
| DELETEPIXELSHADER 55 / SETPIXELSHADER 56 | {dwHandle} | DX8 | skipped | IGNORABLE |
| SETPIXELSHADERCONST 57 | {dwRegister, dwCount} + dwCount*16 | DX8 | skipped | IGNORABLE |
| CLIPPEDTRIANGLEFAN 58 | First vertex byte offset, edge mask, primitive count | DX8 | `dp2.ts` passes the mask to the wireframe fan | Shared fan edge-mask tests |
| DRAWPRIMITIVE2 59 | {primType, FirstVertexOffset (bytes), PrimitiveCount} | DX8 (processed vertices) | dp2.ts:448-453, bytes=true | OK |
| DRAWINDEXEDPRIMITIVE2 60 | {primType, INT BaseVertexOffset (bytes), MinIndex, NumVertices, StartIndexOffset (bytes), PrimitiveCount} | DX8 | dp2.ts:459-472, context.ts:334-352 | OK |
| DRAWRECTPATCH 61 / DRAWTRIPATCH 62 | patches | only with the RTPATCHES/NPATCHES caps, which we don't claim | Dp2Error | IGNORABLE |
| VOLUMEBLT 63 | {dst, src, dwDestX/Y/Z, D3DBOX, dwFlags}, 48 bytes | DX8 with volume textures | skipped (no VOLUMEMAP cap) | IGNORABLE |
| BUFFERBLT 64 | {dst, src, dwOffset, D3DRANGE {Offset, Size}, dwFlags}, 24 bytes | DX8 | dp2.ts:478-482, context.ts:646-654 | OK |
| MULTIPLYTRANSFORM 65 | Multiply the supplied matrix by the current matrix | DX8 | `dp2.ts` multiplies when decoding. XP records SETTRANSFORM only when an app calls both during recording | XP live multiply, state block and replay |
| ADDDIRTYRECT 66 | {dwSurface, RECTL}, 20 bytes | DX8 | dp2.ts:483-489, re-uploads the whole surface | OK |
| ADDDIRTYBOX 67 | {dwSurface, D3DBOX}, 28 bytes | DX8 | same | OK |
| 68+ (DX9 DDI ops) | DX9 DDI only | not sent to a DX8.1 DDI driver | Dp2Error | OK |

## Render states (D3DRENDERSTATETYPE 0-255)

Raster caps claimed (d3d.rs:298-308, DX7): DITHER, ZTEST, SUBPIXEL, FOGVERTEX, FOGTABLE, MIPMAPLODBIAS, ZBIAS, FOGRANGE,
ANISOTROPY, WFOG, ZFOG. Not claimed: ROP2, XOR, PAT, SUBPIXELX, STIPPLE, ANTIALIAS*, TRANSLUCENTSORTINDEPENDENT, WBUFFER.
Misc caps: MASKZ, CULL*, with no MASKPLANES and no LINEPATTERNREP. Texture caps: TRANSPARENCY and ALPHAPALETTE are claimed,
COLORKEYBLEND is not. Shade caps: the stippled-alpha caps are not claimed. All texture blend caps (0xFF) are claimed.

The legacy texture states are written into stage 0 in state.ts:284-334.

| State | Semantics | Sent by | Our handling | Verdict |
|-------|-----------|---------|--------------|---------|
| 0 | unused | - | stored | IGNORABLE |
| TEXTUREHANDLE 1 | texture of stage 0 (DX3-5) | DX3-6 runtimes, which pass the surface handle (capture d3d6-texturehandle) | state.ts:291-293, stage 0 TEXTUREMAP | OK |
| ANTIALIAS 2 | none / sort-dependent / sort-independent | DX3-6 | stored | IGNORABLE (no ANTIALIAS caps) |
| TEXTUREADDRESS 3 | U and V address mode of stage 0 | DX3-6 | state.ts:294-297 | OK |
| TEXTUREPERSPECTIVE 4 | perspective-correct texturing on/off | DX3-6 | stored; we always interpolate perspective correct | IGNORABLE |
| WRAPU 5 / WRAPV 6 | wrapping of coordinate set 0 | DX3-6 | stored; XP's runtime turns them into WRAP0 (capture) | IGNORABLE here, see WRAP0 |
| ZENABLE 7 | FALSE / TRUE / USEW | all | context.ts:500; USEW is treated as Z (WBUFFER not claimed) | OK |
| FILLMODE 8 | point / wireframe / solid | all | context.ts:383-393 | OK (edge flags aside, see ops 3/23/58) |
| SHADEMODE 9 | flat / gouraud / phong | all | pipeline.ts:370, context.ts:458, wgsl flat varyings | OK |
| LINEPATTERN 10 | stipple pattern of lines | DX3-8 | stored | IGNORABLE (LINEPATTERNREP not claimed) |
| MONOENABLE 11 | mono (blue = intensity) model | DX3-6 | stored. The capture shows RM sends 0, and dcmColorModel is RGB | IGNORABLE |
| ROP2 12 | raster op | DX3-6 | stored (capture: 0xd COPYPEN) | IGNORABLE (no ROP2 cap) |
| PLANEMASK 13 | bit mask | DX3-6 | stored | IGNORABLE (no MASKPLANES) |
| ZWRITEENABLE 14 | depth writes | all | context.ts:515 | OK |
| ALPHATESTENABLE 15 | alpha test | all | pipeline.ts:373, wgsl compare | OK |
| LASTPIXEL 16 | draw the last pixel of lines (default TRUE in DX8) | all | stored; GPU lines leave out the last pixel | IGNORABLE (one pixel) |
| TEXTUREMAG 17 | D3DFILTER for magnification | DX3-6 | state.ts:304-306 | OK (matches Wine's mapping) |
| TEXTUREMIN 18 | D3DFILTER_* min/mip | DX3-6 | state.ts:307-320 | OK (MIPLINEAR = linear in the nearest mip, LINEARMIPNEAREST = point between two mips) |
| SRCBLEND 19 / DESTBLEND 20 | D3DBLEND factors, BOTHSRCALPHA/BOTHINVSRCALPHA in SRCBLEND | all | context.ts:532-547 | OK |
| TEXTUREMAPBLEND 21 | D3DTBLEND_* stage 0 setup | DX3-6 (the capture sends 21=2 after the TSS block) | state.ts:338-359; MODULATE takes the texture alpha when the texture has alpha (pipeline.ts:317) | DECAL, MODULATE, DECALALPHA, MODULATEALPHA, COPY and ADD are OK. DECALMASK/MODULATEMASK are approximated: MISSING-BUT-ADVERTISED (minor). With color keys: WRONG, see 41 |
| CULLMODE 22 | none / CW / CCW | all | context.ts:552-555 | OK |
| ZFUNC 23 | D3DCMP | all | context.ts:516 | OK |
| ALPHAREF 24 | 8-bit reference | all | pipeline.ts:276 | OK |
| ALPHAFUNC 25 | D3DCMP | all | pipeline.ts:373 | OK |
| DITHERENABLE 26 | Dithering | all | Stored for state blocks | The driver omits the DITHER cap |
| ALPHABLENDENABLE 27 | blending (DX3-5 BLENDENABLE) | all | context.ts:532 | OK |
| FOGENABLE 28 | fog | all | pipeline.ts:355 | OK |
| SPECULARENABLE 29 | adds specular, enables specular lighting | all | pipeline.ts:364-365 | OK |
| ZVISIBLE 30 | not supported by D3D | DX3-6 (0) | stored | IGNORABLE |
| SUBPIXEL 31 / SUBPIXELX 32 | subpixel correction | DX3-6 | stored; GPUs are always subpixel exact | IGNORABLE |
| STIPPLEDALPHA 33 | screen-door alpha | DX3-6 (RM sends 1) | stored | IGNORABLE (no stippled-alpha shade caps, so blending is used) |
| FOGCOLOR 34 | D3DCOLOR | all | pipeline.ts:279 | OK |
| FOGTABLEMODE 35 | pixel fog mode | all | pipeline.ts:375, wgsl | OK; W vs Z choice for TL is WRONG (likely), see WINFO |
| FOGSTART 36 / FOGEND 37 / FOGDENSITY 38 | fog parameters (eye units for W-fog, 0-1 for Z-fog) | all | pipeline.ts:276-278 | OK (the units problem is the WINFO finding) |
| STIPPLEENABLE 39 | stippling | DX3-6 | stored | IGNORABLE (no STIPPLE cap) |
| EDGEANTIALIAS 40 | antialias edges of lines | DX3-8 | stored | IGNORABLE (no ANTIALIASEDGES) |
| COLORKEYENABLE 41 | Stage 0 texture color-key transparency | DX5–7 and translated DX3 | Both backends filter a distinct key mask alongside the color sample | Browser low-alpha, palettized, RGB565 and mixed-batch cases, XP DX7 keyed texture |
| 42 | unused | - | stored | IGNORABLE |
| BORDERCOLOR 43 | border color stage 0 | DX5-6 | state.ts:324-326 | OK (BORDER address mode not claimed) |
| TEXTUREADDRESSU 44 / V 45 | per axis address mode stage 0 | DX5-6 | state.ts:298-303 | OK |
| MIPMAPLODBIAS 46 | float LOD bias stage 0 | DX5-6 | state.ts:327-329 | OK |
| ZBIAS 47 | 0-16 depth bias | DX5-8 | context.ts:512-523 (not for lines) | OK |
| RANGEFOGENABLE 48 | range-based vertex fog | DX6-8 | pipeline.ts:369, wgsl | OK |
| ANISOTROPY 49 | max anisotropy stage 0 | DX6 | state.ts:330-332 | OK |
| FLUSHBATCH 50 | flush hint | DX5-6 | stored | IGNORABLE |
| TRANSLUCENTSORTINDEPENDENT 51 | order-independent transparency | DX6 | stored | IGNORABLE (cap not claimed) |
| STENCILENABLE 52 to STENCILWRITEMASK 59 | stencil | DX6-8 | context.ts:496-524 | OK |
| TEXTUREFACTOR 60 | TFACTOR color | DX6-8 | pipeline.ts:280 | OK |
| EVICTMANAGEDTEXTURES 61 | DDI only: evict driver-managed textures | DX7-8 | stored | IGNORABLE |
| SCENECAPTURE 62 | DDI only: BeginScene/EndScene | all (capture: 62=1) | stored | IGNORABLE |
| 63 | unused | - | stored | IGNORABLE |
| STIPPLEPATTERN00-31 64-95 | 32x32 stipple | DX3-6 (all 0 in the capture) | stored | IGNORABLE (no STIPPLE cap, stipple size 0) |
| 96-127 | unused | - | stored | IGNORABLE |
| WRAP0 128 to WRAP7 135 | D3DWRAP_U/V/W/(Q): interpolate the coordinate the short way around 0/1 | DX5-8 (the DX5/6 WRAPU/V arrive as WRAP0) | `pipeline.ts` selects the mask by TEXCOORDINDEX, and both vertex shaders unwrap the primitive's coordinates | OK, tested in `render.spec.ts` and the XP conformance suite |
| CLIPPING 136 | clipping by Direct3D | DX6-8 | stored | IGNORABLE (GPUs always clip) |
| LIGHTING 137 | T&L lighting | DX6-8 | pipeline.ts:287, 356 | OK |
| EXTENTS 138 | runtime extents | DX6-7 | stored | IGNORABLE (runtime only) |
| AMBIENT 139 | ambient light | DX6-8 | pipeline.ts:275 | OK |
| FOGVERTEXMODE 140 | vertex fog mode | DX6-8 | pipeline.ts:374 | OK |
| COLORVERTEX 141 | vertex colors in lighting | DX6-8 | pipeline.ts:387 | OK |
| LOCALVIEWER 142 | camera-relative specular | DX6-8 | pipeline.ts:363 | OK |
| NORMALIZENORMALS 143 | normalize normals | DX6-8 | pipeline.ts:362 | OK |
| COLORKEYBLENDENABLE 144 | key as alpha instead of discard | DX7 | stored | IGNORABLE (COLORKEYBLEND not claimed) |
| DIFFUSE/SPECULAR/AMBIENT/EMISSIVEMATERIALSOURCE 145-148 | material sources | DX7-8 | pipeline.ts:385-393 | OK |
| 149, 150 | unused | - | stored | IGNORABLE |
| VERTEXBLEND 151 | 0-3 weights, 255 tweening, 256 0WEIGHTS | DX7-8 | pipeline.ts:357, 372, 396 | OK (0WEIGHTS only applies with indexed blending, which isn't claimed) |
| CLIPPLANEENABLE 152 | user clip planes | DX7-8 | pipeline.ts:376 | OK |
| SOFTWAREVERTEXPROCESSING 153 | mixed-mode device | DX8 (runtime) | stored | IGNORABLE |
| POINTSIZE 154, POINTSIZE_MIN 155, POINTSPRITEENABLE 156, POINTSCALEENABLE 157, POINTSCALE_A-C 158-160 | point sprites | DX8 | pipeline.ts:281-285, 400-402, wgsl | OK |
| MULTISAMPLEANTIALIAS 161 / MULTISAMPLEMASK 162 | multisampling | DX8 | stored | IGNORABLE (no multisample types) |
| PATCHEDGESTYLE 163 / PATCHSEGMENTS 164 | patches | DX8 | stored | IGNORABLE (no patch caps) |
| DEBUGMONITORTOKEN 165 | debug | DX8 | stored | IGNORABLE |
| POINTSIZE_MAX 166 | max point size | DX8 | pipeline.ts:282, clamped to 64 (caps max_point_size 64) | OK |
| INDEXEDVERTEXBLENDENABLE 167 | indexed blending | DX8 | stored | IGNORABLE (MaxVertexBlendMatrixIndex 0) |
| COLORWRITEENABLE 168 | channel write mask (bits match GPUColorWrite) | DX8 | context.ts:549-550 | OK |
| DELETERTPATCH 169 | DDI only | DX8 | stored | IGNORABLE |
| TWEENFACTOR 170 | tweening factor | DX8 | pipeline.ts:285, wgsl | OK |
| BLENDOP 171 | blend operation | DX8 | context.ts:538-545 | OK |
| POSITIONORDER 172 / NORMALORDER 173 | N-patch degrees | DX8 | stored | IGNORABLE (NPATCHES not claimed) |
| 174-255 | DX9 states (SCISSORTESTENABLE, SLOPESCALEDEPTHBIAS, ...) | DX9 runtime, which shouldn't send them to a DX8.1 DDI driver without caps | stored | IGNORABLE |

## Notes per finding

1. **WRAP0-7.** For wrapped lines and triangles, both vertex shaders fetch adjacent vertices through the index buffer.
   Each enabled component interpolates along the smallest arc containing the primitive's coordinates. The shaders use
   the output of texture coordinate generation and transformation. The sampler repeats the wrapped axes.
2. **Color keys.** Keep the key out of the decoded alpha, or decode keyed alpha only for the discard test. When
   COLORKEYENABLE is FALSE, the texture's alpha is that of its format. `StageTexture.alpha` should be `hasAlpha(format)`
   only, so legacy MODULATE takes the diffuse alpha for keyed RGB textures. Ideally the key applies on every stage that
   samples a keyed texture.
3. **Alpha palettes.** context.ts:203 should store `entries[i*4+3]` as alpha when the palette is flagged DDRAWIPAL_ALPHA
   (SETPALETTE dwPaletteFlags, 0x2000 in ddrawi.h, worth checking against the header), and 255 otherwise.
4. **WINFO.** Decode WINFO into the state. For pretransformed vertices, use W-fog (start/end in eye units, depth = 1/rhw)
   when the runtime reports a perspective w range, and Z-fog otherwise. A capture of a DX5/6 TLVERTEX program with
   FOGTABLEMODE=LINEAR is needed to confirm the values XP's runtime sends (and whether it ever sends SETTRANSFORM to a
   non-T&L HAL device).
5. **Edge flags.** In wireframe, emit only the edges whose flag is set: wFlags bits 0x100/0x200/0x400 for v1-v2, v2-v3 and
   v3-v1, and dwEdgeFlags bit i for edge i of the _IMM and clipped fans.

## Sources

- WDK d3dhal: D3DHAL_DP2OPERATION, https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/d3dhal/ne-d3dhal-_d3dhal_dp2operation
- D3DHAL_DP2STARTVERTEX (which ops have it), https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/d3dhal/ns-d3dhal-_d3dhal_dp2startvertex
- D3DHAL_DP2WINFO, https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/d3dhal/ns-d3dhal-_d3dhal_dp2winfo
- D3DHAL_DP2CLEAR (COMPUTERECTS, spare RECT), https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/d3dhal/ns-d3dhal-_d3dhal_dp2clear
- D3DHAL_DP2SETPALETTE (DDRAWIPAL_ALPHA), https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/d3dhal/ns-d3dhal-_d3dhal_dp2setpalette
- D3DRENDERSTATETYPE (driver view, SCENECAPTURE, EVICTMANAGEDTEXTURES, DELETERTPATCH, WRAP semantics, LASTPIXEL, FOG units), https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/d3d9types/ne-d3d9types-_d3drenderstatetype
- Wine include/d3dhal.h (struct layouts), https://github.com/wine-mirror/wine/blob/master/include/d3dhal.h
- Wine include/d3dtypes.h (DX3-7 render state values), https://github.com/wine-mirror/wine/blob/master/include/d3dtypes.h
- Wine dlls/ddraw/device.c (TEXTUREMAPBLEND, TEXTUREMAG/MIN mapping; COLORKEYENABLE on for version 1 devices), https://github.com/wine-mirror/wine/blob/master/dlls/ddraw/device.c
- Range-based fog / fog units, https://msdn.microsoft.com/en-us/windows/hardware/drivers/display/range-based-fog
- Captures: apps/web/bastiaan/web/test/gpu/d3d/captures/d3d6-retained.json.gz, d3d6-texturehandle.json.gz, d3d8-stencil.json.gz, d3d9-stream-offset.json.gz
