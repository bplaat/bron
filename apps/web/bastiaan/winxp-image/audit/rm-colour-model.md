# Why Retained Mode reports MONO on our HAL, and why its meshes fail

This is the original investigation. See the [current plan tracker](../README.md#graphics-compatibility-plan) for implementation and verification status.

Investigated read-only. Disassembled with Homebrew `llvm-objdump -d` (no code run):

- LEGO Rock Raiders' `D3DRM.DLL` (DX6, 1999-01-08), `apps/web/bastiaan/winxp-image/software/lego-rock-raiders/game/D3DRM.DLL`
- XP's own `d3drm.dll`, `d3dim.dll`, `d3dim700.dll` and `ddraw.dll`, unpacked with `bsdtar` from `winxp-image/winxp.iso` (`I386/*.DL_`) into `scratchpad/xp/`

Wine sources (master), fetched raw:

- https://gitlab.winehq.org/wine/wine/-/raw/master/dlls/ddraw/ddraw.c (`enum_devices_d3d3`, `ddraw_d3dcaps1_from_7`, `ddraw_get_d3dcaps`)
- https://gitlab.winehq.org/wine/wine/-/raw/master/dlls/ddraw/tests/ddraw1.c (`test_enum_devices` callback, about lines 16380-16420; ddraw2.c and ddraw4.c have the same checks)
- https://gitlab.winehq.org/wine/wine/-/raw/master/dlls/d3drm/device.c (`GetColorModel` is a stub there, so Wine's d3drm can't settle this)

## 1. How d3drm picks the colour model: from the HEL description only

Both D3DRM builds work the same way. When they set up the device they call `IDirect3DDevice3::GetCaps(&hw, &hel)` (falling back to `IDirect3DDevice::GetCaps`), then:

```
colour_model = (hel.dcmColorModel == D3DCOLOR_RGB) ? D3DCOLOR_RGB (2) : D3DCOLOR_MONO (1)
```

- Rock Raiders' D3DRM.DLL: `0x6479d22b..0x6479d2a5`. It reads the HW desc into `device+0x5cc` and the HEL desc into `device+0x698` (D3DDEVICEDESC v2, 0xcc bytes) through the helper at `0x647d17d3`. That helper does QI for `IID_IDirect3DDevice3` and calls `GetCaps` at vtable +0xc. Then it runs `cmpl $0x2, 0x6a0(%esi); sete al; inc eax; mov eax, 0x6c(%esi)`. `0x6a0` is `hel.dcmColorModel`.
- XP d3drm.dll: `0x6d81d64b..0x6d81d6da`. Same code, with v3 descs (0xfc bytes) at `0x5cc` and `0x6c8`: `cmpl $0x2, 0x6d0(%esi)` is `hel.dcmColorModel`.
- `IDirect3DRMDevice::GetColorModel` just returns `device+0x6c` (DX6 DLL: `0x6479446c`).

The same block saves only two other facts:

- "Hardware": `hw.dpcTriCaps.dwTextureCaps != 0` (XP `+0x7ec`, DX6 `+0x78c`).
- Fog: `dpcTriCaps.dwRasterCaps` FOGTABLE/FOGVERTEX, taken from HW if `hw.dpcTriCaps.dwShadeCaps != 0`, else from HEL.

Nothing in the HAL desc decides the colour model: not `dcmColorModel`, not `dlcLightingCaps.dwLightingModel`/`dwNumLights`, not `dwDeviceRenderBitDepth`, `dwFlags` or `dwDevCaps`.

## 2. The runtime always gives a HAL a HEL desc with `dcmColorModel = 0`, whatever the driver says

- XP's `ddraw.dll` loads `D3DIM.DLL` for DirectDraw objects that aren't DirectDraw7 and `D3DIM700.DLL` only for DD7 (`0x7376d0ea`: `cmpl $0x700`, then string `D3DIM.DLL` at `0x7376d22c`). D3DRM and the DX3-6 tests use `DirectDrawCreate`, so their GetCaps comes from **d3dim.dll**.
- In d3dim.dll, the HAL provider's GetCaps is at `0x6d921282`. It copies the driver's `D3DHAL_GLOBALDRIVERDATA.hwCaps` plus the extended caps into the HW desc. It then fills the HEL desc **from a static template at `0x6d96f398`** and copies only the HW `dwMaxBufferSize`/`dwMaxVertexCount` into it. The template holds:
    - `dwFlags 0x1f` (COLORMODEL|DEVCAPS|TRANSFORMCAPS|BCLIPPING|LIGHTINGCAPS)
    - **`dcmColorModel 0`**
    - `dwDevCaps 0x1` (FLOATTLVERTEX)
    - transform caps CLIP, `bClipping` TRUE
    - lighting caps `0xf`, `D3DLIGHTINGMODEL_RGB`, 0 lights
    - empty prim caps
- Wine's conformance test shows the same HEL desc on real Windows for every HAL device: `ok(!hel->dcmColorModel)`, `hel->dlcLightingCaps.dwCaps == POINT|SPOT|DIRECTIONAL|PARALLELPOINT`, model RGB. Wine reproduces it in `enum_devices_d3d3`: "HAL devices have a HEL dcmColorModel of 0". Our test log shows the same ("HEL color model 0").

**Result: on Windows XP, d3drm gives MONO for every HAL device, on any real card too. The driver can't change this.** No `dcmColorModel`, lighting model, light count, shade or blend cap, or `dwFlags`/`dwDevCaps` value in `v86disp/d3d.rs` reaches that HEL field.

Confidence is high: the same rule in two D3DRM builds, the static template in d3dim.dll, and Wine's test of real Windows all agree.

So the test's expectation "RM on the HAL uses RGB" doesn't match real XP behaviour. **There's no driver caps fix for the colour model, so I'm not proposing a `d3d.rs` change for it.** The real defect is that MONO-on-HAL rendering fails on our driver, while on real hardware it works (Rock Raiders on the XP HAL is exactly this case).

The other device cases fit the same rule:

- `IID_IDirect3DRGBDevice`: the software provider's HEL is the RGB emulation's desc, so the model is 2.
- NULL guid, "default device": d3drm first runs a hardware `FindDevice` that requires prim caps (XP `0x6d802ca0`, DX6 `0x6478dc39`):

    | Field     | Required value                 |
    | --------- | ------------------------------ |
    | flags     | `0xf8ec`                       |
    | misc      | CULLCCW                        |
    | raster    | FOGVERTEX                      |
    | zcmp      | LESSEQUAL                      |
    | **shade** | **`0x2000` ALPHAFLATSTIPPLED** |
    | texture   | PERSPECTIVE\|TRANSPARENCY      |
    | filter    | NEAREST                        |
    | blend     | MODULATE\|COPY                 |
    | address   | WRAP                           |

    We don't claim ALPHAFLATSTIPPLED. If that search fails, it falls back to a software MONO search (`dcmColorModel=1`, `0x6478dcc1`), which finds **Ramp Emulation** (XP ships `d3dramp.dll`). That's why the default device says 1 and renders: it isn't our HAL. This step is inferred: I didn't trace how d3dim's FindDevice compares prim caps.

## 3. Where D3DRMERR_BADDEVICE (0x88760315) comes from at Render

D3DRM turns several failed D3D calls into BADDEVICE. The ones on the mesh path, in XP d3drm.dll:

- `0x6d83c47b..0x6d83c488`: `IDirect3DDevice::Execute(executeBuffer, viewport, D3DEXECUTE_CLIPPED or UNCLIPPED)`. This is vtable +0x20 on the `IDirect3DDevice` at `device+0x5b8`; failure jumps to `0x6d83c540`. The DX6 DLL has the same at `0x647a6e9e` and similar sites.
- `0x6d839d5f..0x6d839d74`: `IDirect3DMaterial::GetHandle(IDirect3DDevice)` (vtable +0x18) for each face material (DX6 DLL `0x647bf50b`). Just before it, `IDirect3D::CreateMaterial` (vtable +0x18 on `device+0x5b4`).
- The background/clear path's surface calls (`0x6d8210b7`, vtable +0x80) succeed, because the empty scene renders.

An empty scene creates no materials and executes no buffer. A mesh does both. D3DRM draws through **DX3-style execute buffers on `IDirect3DDevice` (v1)**. The execute buffer it builds (XP `0x6d83a28f..`) contains:

- `D3DOP_SETSTATUS`
- `D3DOP_STATELIGHT` with `D3DLIGHTSTATE_MATERIAL` = the GetHandle result
- `D3DOP_PROCESSVERTICES`: TRANSFORMLIGHT, or TRANSFORM when RM lit the vertices itself
- `D3DOP_TRIANGLE`
- `D3DOP_BRANCHFORWARD`

d3dim.dll runs these in its own execute loop (`0x6d91e2be`; PROCESSVERTICES at `0x6d91da50` never fails) and sends the triangles to our DrawPrimitives2.

**The DX6 immediate-mode cases in `v86gputest/d3d6.rs` all draw with DrawPrimitive. None of them goes through `CreateExecuteBuffer`/`SetExecuteData`/`Execute` or `IDirect3DMaterial::GetHandle` on `IDirect3DDevice`, so that whole path hasn't been tested on our HAL.** The failure is almost certainly there: `Execute` returns an error (from our `draw_primitives2`, or `D3DERR_COMMAND_UNPARSED` from the page's `decode`), or `GetHandle` fails. The page logs a rejected DP2 only at `console.debug('[winxp] DrawPrimitives2: ...')` (`web/src/gpu/d3d/host.ts:173`). The e2e log doesn't capture that, so `gpu-test.log` can't say which.

I couldn't find the single failing call statically, so I'm not proposing a one-line fix (confidence it's in Execute/GetHandle: medium). Next steps:

1. Add a DX5-style immediate-mode case on the HAL to `d3d6.rs`:
    - `IDirect3D::CreateMaterial`, `IDirect3DMaterial::GetHandle(IDirect3DDevice)`
    - `CreateExecuteBuffer`, `SetExecuteData`
    - an execute buffer with STATELIGHT MATERIAL, PROCESSVERTICES (TRANSFORMLIGHT and TRANSFORM), TRIANGLE and EXIT
    - `Execute` with CLIPPED and UNCLIPPED
    - log every HRESULT.
2. Forward `[winxp] DrawPrimitives2:` debug messages into the e2e log.

Whichever call fails is the driver/page bug to fix. The RM test should then expect colour model 1 on the HAL and only require that it renders.

## 4. Other caps findings (`apps/web/bastiaan/winxp-image/guest/src/bin/v86disp/d3d.rs`)

- **`prim_caps().dw_shade_caps` (line 314) has a wrong bit.** `0x20` is `D3DPSHADECAPS_COLORPHONGRGB`, not specular flat; `SPECULARFLATRGB` is `0x80`. The comment says "Flat and Gouraud color, specular...", so change `0x20` to `0x80`. We also claim no MONO shade bits (`COLORFLATMONO 0x1`, `COLORGOURAUDMONO 0x4`, `SPECULARFLATMONO 0x40`, `SPECULARGOURAUDMONO 0x100`). Every D3DRM-on-HAL device is MONO (section 2), and Wine's `ddraw_get_d3dcaps` passes all MONO shade bits through. Adding them is cheap and DX8 ignores them, but I didn't find anything that requires them.
- **V1 `dpc_tri_caps.dwTextureCaps` has no `D3DPTEXTURECAPS_CUBEMAP` (0x800)**, while `caps8` claims it and the driver handles `DDSCAPS2_CUBEMAP`. DX7 builds `D3DDEVICEDESC7.dpcTriCaps` from these V1 caps, so DX7 programs won't see cube maps. Add `0x800` to line 316 (DX5/6 ignore the bit).
- **Lighting caps `[16, 0x7, 1, 8]` (line 367) leave out `D3DLIGHTCAPS_PARALLELPOINT` (0x8).** DX3-5 programs and RM's `D3DRMLIGHT_PARALLELPOINT` use it, and the runtime's own HEL template and Wine advertise `0xf`. Only claim it if the page lights parallel-point lights; otherwise it's a gap old programs may hit.
- **`dw_texture_blend_caps: 0xFF` (line 319) claims `DECALMASK` (0x10) and `MODULATEMASK` (0x20).** These are the old mask blends that almost no driver implemented. Claim them only if `TEXTUREMAPBLEND` 4/5 are rendered.
- **`dw_max_vertex_count`.** XP's d3dim.dll allocates TL scratch from this value at `0x6d91e303`. It adds 1024 bytes (`0x6d91d5d2`), converts back to 32-byte vertices (`0x6d9134dc`), and rejects counts above 65535 (`0x6d919a1d`). A probe passed at 65503 and failed at 65534. The driver reports 2048 to keep upfront scratch allocations small.
- **Consistent:**
    - `dw_flags` D3DDD_ALL, `dcm_color_model` RGB (Wine's test shows real HALs report RGB in the HAL desc)
    - transform CLIP and `b_clipping`
    - `dwNumLights` 8 = extended `dw_max_active_lights` 8 = `caps8.max_active_lights`
    - render and Z depths 16/32 (d3drm makes its Z buffer at the highest `dwDeviceZBufferBitDepth`, 32, which maps to Z24X8)
    - `dw_max_buffer_size` 0 (Wine: 0 on every Windows driver; d3dim.dll's CreateExecuteBuffer treats 0 as no limit, `0x6d924ba3`)
    - filter, address, z/alpha compare and blend caps against `caps8`
    - extended texture-op and FVF caps against `caps8`
    - `dw_vertex_processing_caps` (VERTEXFOG is DX7-only, TWEENING DX8-only)
    - the dev caps (DX8 adds only PUREDEVICE).
- **Not claimed but needed by the RM default-device search:** `D3DPSHADECAPS_ALPHAFLATSTIPPLED` (0x2000). Without it, NULL-guid RM devices get Ramp Emulation instead of our HAL (likely; see section 2). Only claim it if stippled alpha is acceptable to approximate with blending.
