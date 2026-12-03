# v86disp GDI + DirectDraw completeness audit

This is the original investigation. See the [current plan tracker](../README.md#graphics-compatibility-plan) for implementation and verification status.

Scope: every GDI call `v86disp` hooks and every DirectDraw HAL callback / flag it accepts, the page that executes them
(`web/src/gpu/device.ts`, `web/src/gpu/blit.ts`), and the open stale-readback bug of the Direct3D 7/8 conformance cases.
Read-only audit; no code changed.

Paths are relative to `apps/web/bastiaan/`. `G` = `winxp-image/guest/src/bin/v86disp/`, `T` = `winxp-image/guest/src/bin/v86gputest/`,
`W` = `web/src/gpu/`.

---

## 1. Fixed stale readbacks at 32 bpp

Symptom: `T/d3d8.rs:1164` "color write mask" reads `404060`, the expected colour of the case before it
("blend operation", `T/d3d8.rs:1151`). Both D3D7 (`T/d3d7.rs:147` `compare` -> `locked(target, DDLOCK_READONLY)`) and
D3D8 (`T/d3d8.rs:458` `pixels` -> `LockRect(D3DLOCK_READONLY)` on the back buffer) use ONE render target for all cases,
so the VRAM of the target still holds the previous case's readback. A stale result therefore means that **no store of
the new picture landed before the guest read the VRAM**: either no readback was started, the guest stopped waiting, or an
older store landed after the new one.

### Path traced

1. Guest Lock: `G/ddraw.rs:413` `dd_lock` -> `d3d::vram_span` (`G/d3d.rs:783`) -> `d3d::access(pdev, span, write=false)`
   (`G/d3d.rs:697`). `access` is a no-op when `pdev.d3d.used` is false (`G/d3d.rs:698`).
2. `send` (`G/d3d.rs:679`) runs `GPU_OP_D3D_ACCESS` synchronously; the page writes the fence into word 4 of the static
   command buffer (`W/d3d/host.ts:94-99`, `D3D_ACCESS_FENCE = 4`), the guest copies it back (`G/d3d.rs:689-690`).
3. Page: `Surfaces.access` (`W/d3d/surfaces.ts:349-362`): for every VRAM surface overlapping the span:
   `gpuNewer && texture` -> `readBack` (new fence); else pending readback -> its fence; else on write `wrote()`.
   Returns the **maximum** fence only.
4. `readBack` (`W/d3d/surfaces.ts:445-475`): clears `gpuNewer`, starts `backend.read`; the store (`:449-455`) runs
   before the promise settles (WebGPU `W/d3d/backends/webgpu/backend.ts:184-202`, WebGL2 `.../webgl/backend.ts:189-227`);
   `pending.delete(fence)` in `finally`.
5. Guest wait: `G/d3d.rs:716-731`: polls `V86_CMD_GPU_FENCE` (`W/device.ts:292` -> `fenceDone` = `!pending.has(f)`,
   `W/d3d/surfaces.ts:368`), after 1000 spins `hlt` per poll, **gives up silently after 1000 halts**
   (`MAX_FENCE_HALTS`, `G/d3d.rs:30`, `:726-728`), then `dd_lock` returns NOTHANDLED and the app reads VRAM.
6. DP2: `G/d3d.rs:1148` `draw_primitives2` -> `W/d3d/host.ts:144` -> `Context.execute` -> `finally flush()`
   (`W/d3d/context.ts:246-248`) -> `backend.render` and `pass.target.gpuNewer = true` (`W/d3d/context.ts:657-668`).
   So every DP2 call that reaches the page marks its target GPU-newer before the driver returns.

### Hypotheses, most likely first

**H1 - the fence wait times out silently (counted in interrupts, not time).** `G/d3d.rs:718-729` stops after
`MAX_FENCE_HALTS = 1000` halts and returns as if the surface were current. The comment assumes "10 to 16 seconds of
clock ticks", but each `hlt` ends on *any* interrupt, so 1000 halts can be much shorter: with a 1 ms timer
(`timeBeginPeriod`), an interrupt storm or a pending interrupt that makes `hlt` return at once, they may last well
under a second. The first Direct3D run is at 32 bpp (`T/main.rs:342-348`: `[32, 16]`, D3D8 first, then D3D9, then D3D7).
That is where WebGPU/WebGL2 compile pipeline variants for the first time ("blend operation" = BLENDOP_MAX, "color write
mask" = a new write mask). The e2e runs headless Chrome with `--enable-unsafe-webgpu` (`web/playwright.config.ts:30`),
which is a software adapter in CI, so the first readback after a new pipeline can be slow. This explains the observed
facts:
- only 32 bpp, which runs first, while the 16 bpp run finds the pipelines cached;
- intermittent, because it depends on timing;
- a store never skipped, which still lands, just after the guest read the VRAM;
- a replay renders correctly.

Check it by counting timeouts: make `access` report `halts == MAX_FENCE_HALTS` (a backdoor log or a counter word), or
log `performance.now()` between `readBack` and `fenceDone` at the page. Fix: wait by elapsed time
(`EngQueryPerformanceCounter`), not by halt count, and never return a stale lock silently. On timeout, fail the Lock
with `DDERR_WASSTILLDRAWING` (the runtime retries with `DDLOCK_WAIT`) or keep waiting.

**H2 - out-of-order stores, and the guest waits only on the maximum fence.** `Surfaces.access` returns
`Math.max(fence, ...)` (`W/d3d/surfaces.ts:353,356`) and `fenceDone` checks only that one fence (`:368-370`). Lower
fences of the same access, and older readbacks of the same surface still in flight, can complete *after* the guest
continues. Their store has no "newer readback exists" guard: `store` only checks `surface.writes` (`:450`), and `readBack`
replaces `surface.readback` (`:462`). An older readback holding an older picture can therefore overwrite a newer one.
On WebGL2 each readback polls in its own `setTimeout` chain (`.../webgl/backend.ts:206-224`). Nested timeouts are clamped
to 4 ms, so a younger chain at nesting level 1 can run its poll first, and the completion order flips. This needs an
earlier readback of the target that nobody waited for, which H1 produces (or `settle()`, `W/d3d/surfaces.ts:373`, in the
real page). H2 makes H1 worse: even a later correct wait may be followed by the stale store. Fix:
1. `fenceDone(f)` should be true only when no pending fence `<= f` remains.
2. `store` should return when `surface.readback?.fence !== fence` and a newer readback has started (a per-surface
   sequence number).

**H3 - the Lock reaches the page before the DP2 batch that rendered the case.** Then `gpuNewer` is false, `access`
returns fence 0, and the guest reads the previous readback. The DX7 ddraw `Lock` flushes the devices that use the surface
(FlushD3DStates), and D3D8 `LockRect` syncs on the surface's batch, so this should not happen with Microsoft's runtimes.
It would also be deterministic, not intermittent. Rank: low. Check: add the page's `draws` counter
(`W/d3d/host.ts:75`) to the access log. If no DP2 arrives between the previous Lock and this one, the runtime didn't
flush.

**H4 - the readback found no surface or a second, aliasing one.** `access` matches by VRAM area
(`W/d3d/surfaces.ts:304-307`, `overlaps` `:63-80`). The span (`G/d3d.rs:783-815`) and the registered area
(`W/d3d/surfaces.ts:116-126`) are built from the same `fp_vid_mem` / `l_pitch` / `w_width`, so the target always
matches. A **stale Surface** from the D3D8/D3D9 runs at the same heap rows can match as well. That happens if its
destroy never arrived: `destroy_surface` sends only while `pdev.d3d.used` (`G/d3d.rs:1042-1047`), and `used` is cleared
whenever an access PUNTs because the page has no VRAM surfaces (`G/d3d.rs:712-714`, `W/d3d/host.ts:98`). A stale
surface with `gpuNewer` gets its own readback in the same access, with H2's ordering risk, and its store writes an old
picture over the shared rows. Check: log `[...surfaces.all].length` and the matched surfaces per access during the
D3D7/8 32 bpp run. Fix: send destroys regardless of `used`, or key `used` on registered surfaces and not on the last
access.

**H5 - the fence word is lost (compiler).** `send` keeps a `&mut` to the static buffer across the backdoor call and
reads `buffer[..N]` afterwards (`G/d3d.rs:681-691`). The `asm!` in `port::backdoor` (`winxp-image/guest/src/port.rs:50-65`)
has no `nomem`, so it clobbers memory and forwarding should not happen. Unlikely, but if the fence were always read as
0, every Lock would race. Check: log the fence the guest sees.

Rejected: the store being skipped (the user verified it never is), and `filled()` GPU clears (`W/d3d/surfaces.ts:322-346`
only run for exact full-surface 2D fills, which the D3D cases don't issue).

---

## 2. Hooked GDI calls and capabilities

`G/main.rs:619-626` hooks BITBLT, COPYBITS, STRETCHBLT, TEXTOUT, STROKEPATH, LINETO, ALPHABLEND and TRANSPARENTBLT. It
does **not** hook SYNCHRONIZE, FILLPATH, STROKEANDFILLPATH, PAINT, GRADIENTFILL or PLGBLT. Functions are registered at
`G/main.rs:908-938`: the above plus DrvRealizeBrush, pointer, palette, mode and DirectDraw entries. GCAPS
(`G/main.rs:373-381`): OPAQUERECT, ALTERNATEFILL, WINDINGFILL, MONO_DITHER, ASYNCMOVE, DIRECTDRAW, plus PALMANAGED and
COLOR_DITHER at 8 bpp. Every hooked call first runs `sync()` (`G/gdi.rs:124-138`), which waits for Direct3D readbacks
of the VRAM it reads or writes, and then either has the page draw the whole call or hands it to `Eng*` unchanged.

Tests: guest `T/gdi.rs` draws each case into a DIB through the engine and onto the screen, then compares every pixel with
tolerance 0 (alpha: 1), **at 32 and 16 bpp only** (`T/main.rs:328`). Page unit tests are in `web/test/gpu/blit.test.ts`
and `device.test.ts`.

| Operation / flag | Documented semantics | Encoded / executed | Tested | Verdict |
|---|---|---|---|---|
| DrvBitBlt, ROP3 with fg == bg | ROP4: low byte foreground ROP3, high byte background; they are equal when there's no mask | `G/gdi.rs:300-386`, `:388-415`; `W/blit.ts:254-363`, `rop3` `:206-217` | T "solid fills", "32 bpp sources with ROPs"; blit.test "any ROP in 8,16,32" | OK |
| ROP4 fg != bg / psoMask | Mask selects fg/bg ROP | punted `G/gdi.rs:320-322`, `:404` | - | PUNTED |
| Solid brush (iSolidColor) | Colour in the target format | `G/gdi.rs:335-337`; fill fast path `W/blit.ts:324-331` | T solid fills | OK |
| Pattern brush + origin (pptlBrush) | Pattern pixel (x,y) = pat[(y-org.y) mod 8][(x-org.x) mod 8] | realize `G/gdi.rs:471-518`, origin `:343-344`; `W/blit.ts:307,347,358` | T "hatch and pattern brushes" (SetBrushOrgEx 3,5) | OK |
| Non-8x8 / masked / unrealizable brush | Driver may fail DrvRealizeBrush; then the engine realizes it | `G/gdi.rs:489-498` returns 0, blit punts at `:338-340` | - | PUNTED |
| Pattern AND source ROPs with a *pattern* brush (e.g. MERGECOPY with a hatch) | Generic ROP3 | same path | only with solid brushes (T MERGECOPY/PSDPXAX) | UNTESTED-RISKY (low; generic code) |
| XLATEOBJ trivial / identity | Pixels unchanged | `G/gdi.rs:161-186` | T 32 bpp sources | OK |
| XLATEOBJ XO_TABLE (1/4/8 bpp sources) | Index -> destination pixel | table pushed `G/gdi.rs:357,380`; `W/blit.ts:356` | T "indexed and 24 bpp sources" (8, 4, 1 bpp); blit.test | OK |
| 24 bpp -> 32 bpp | RGB copied, X = 0 | `G/gdi.rs:162`; `W/blit.ts:274` | T true_color | OK |
| 16 bpp 555 DIB -> 565, 32 bpp RGB-order DIB, 16 <-> 32 | Real conversion | channel probe `G/gdi.rs:176-185` returns None | - | PUNTED |
| XO_TABLE with index >= cEntries | Undefined | `xlate[s] ?? 0` `W/blit.ts:356` | - | OK (degenerate) |
| CLIPOBJ DC_TRIVIAL / DC_RECT / DC_COMPLEX | Enumerate rects; DC_RECT = rclBounds | `G/gdi.rs:194-243` (<= 1024 rects, else punt) | T "complex clipping" (elliptic region) | OK |
| Overlapping screen copy, any clip order | Must read the source before writing | source snapshot `W/blit.ts:133-165,294` | T "overlapping screen copies"; blit.test overlap | OK (order independent) |
| Source from paged-out / absent guest memory | - | `W/blit.ts:160` Punt | blit.test "declines..." | PUNTED |
| Bottom-up DIB (negative lDelta) | pvScan0 = first scan line | `G/gdi.rs:83-87`; `W/blit.ts:154` | blit.test negative pitch; T DIBs are top-down | OK |
| DrvCopyBits | SRCCOPY without brush; also device -> DIB | `G/gdi.rs:417-444` (device -> DIB punts, `target()` `:145-148`) | T (GDI uses it for screen copies) | OK |
| DrvTextOut solid fg, R2_COPYPEN, opaque rect | Glyphs fg, prclOpaque filled with pboOpaque, both clipped by pco | `G/gdi.rs:560-703`; `W/blit.ts:372-412` | T "text", "complex clipping" (transparent, opaque, ETO_OPAQUE, monospaced) | OK |
| Text: FO_GRAY16 / ClearType / prclExtra / non-COPYPEN / pattern fg / vertical/reversed monospace | - | punted `G/gdi.rs:584-591` | - | PUNTED |
| Text: long batches split over several commands, STROBJ_bEnum path (pgp == NULL) | - | `G/gdi.rs:525-544,654-663` | not exercised (short strings) | UNTESTED-RISKY (low; idempotent redraw on punt) |
| Text: GLYPHBITS rows | 1 bpp, rows byte-aligned | `W/blit.ts:378` | T text | OK |
| DrvLineTo, solid cosmetic, axis-aligned, all ROP2 | Last pixel excluded | `G/gdi.rs:919-941`, `line_rect` `winxp-image/guest/src/gpu.rs:390-400`, ROP2 -> ROP3 `G/gdi.rs:281-292` | T "lines" (incl. reverse direction and XOR) | OK |
| DrvStrokePath cosmetic, integer points, no Béziers/styles | Same, per segment; PD_CLOSEFIGURE adds the closing segment | `G/gdi.rs:829-917` | T Polyline (open); closed figure (Rectangle with NULL brush) not tested | UNTESTED-RISKY (low) |
| Diagonal / styled / geometric / fractional lines | - | punted | - | PUNTED |
| DrvStretchBlt COLORONCOLOR, enlarge and shrink | Shrink drops pixels, enlarge replicates | `G/gdi.rs:949-1075`; `sampling` `W/blit.ts:239-246` | T "stretching", "shrinking" (2x, 3x, 64->50, 64->90, 2:1) | OK for the tested ratios |
| StretchBlt BLACKONWHITE / WHITEONBLACK enlarge | Replicates | `G/gdi.rs:1043,1056` | T BLACKONWHITE 32->96 | OK |
| BLACKONWHITE / WHITEONBLACK shrink, HALFTONE, mask | AND/OR combining, halftone | punted `G/gdi.rs:989-992,1046-1047` | - | PUNTED |
| StretchBlt mirrored (prclDest not well ordered) | Reverse the requested axes, with nearest-pixel ties advancing in reversed source order | `G/gdi.rs`; `sampling` in `W/blit.ts` | T "mirrored stretching" at 8, 16 and 32 bpp, plus the 2-to-3 blit unit case | OK for the tested ratios |
| StretchBlt within one surface, overlapping | - | punted unless src == dst rect `G/gdi.rs:1011-1016` | - | PUNTED / OK |
| DrvTransparentBlt (iTransColor in the source format, prclDst well ordered) | Skip source pixels equal to the key | `G/gdi.rs:1077-1114`; key compared before xlate `W/blit.ts:355` | T "transparent copies" (32 bpp, 8 bpp table, 2x enlarge) | OK as tested; **shrinking** TransparentBlt untested -> UNTESTED-RISKY. Raw 32-bit compare includes the X byte; the T case keys a noise DIB whose X bytes are random, so a pass means it matches the engine |
| DrvAlphaBlend AC_SRC_OVER, const and AC_SRC_ALPHA, 32 bpp only, no stretch | Premultiplied: D = S*SCA + (1 - Sa*SCA)*D | `G/gdi.rs:1119-1197`; `W/blit.ts:417-485` | T "alpha blending" (tolerance 1) | OK |
| AlphaBlend at 16/8 bpp, stretched, non-identity xlate | - | punted | - | PUNTED |
| AlphaBlend source == destination, overlapping | Engine reads as it writes | page snapshots the source `W/blit.ts:437` | - | UNTESTED-RISKY (rare) |
| **Unhooked engine drawing (FillPath, StrokeAndFillPath, Paint, GradientFill, PlgBlt) on a primary that is a D3D target** | GDI calls DrvSynchronizeSurface before drawing on a device surface, if hooked | no HOOK_SYNCHRONIZE (`G/main.rs:619-626`), so no `sync()` | - | **WRONG**: fullscreen D3D7 flip chain (primary registered as RT), then GDI `Ellipse`/`Polygon` on it. The engine reads and writes the VRAM before the GPU picture is read back, and the page never marks the GPU copy stale, so a later readback overwrites the GDI drawing or a later draw uses the old texels |
| 8 bpp desktop (PALMANAGED, palette-index brushes and text, XO_TABLE 8 -> 8) | Palette-mapped screen output | same code | GDI cases compare the screen to a compatible 8 bpp bitmap via RGB readback | OK for the tested operations |
| DrvRealizeBrush with RB_DITHERCOLOR (GCAPS_*_DITHER without DrvDitherColor) | Driver may decline; the engine dithers | `G/gdi.rs:481-495` returns 0 (pattern NULL) | - | PUNTED |

## 3. DirectDraw HAL

Callbacks: `G/ddraw.rs:159-206`. Caps: `G/ddraw.rs:98-123` (BLT, BLTCOLORFILL, BLTSTRETCH, COLORKEY; SRCBLT and DESTBLT
keys without colour spaces; stretch, shrink and mirror FX; `dwRops` = SRCCOPY only). Blits run through
`G/ddraw.rs:519-641` -> `G/gdi.rs:1204` -> `W/blit.ts:254`. Tests: `T/ddraw.rs` at 8, 16 and 32 bpp, 640x480
fullscreen, read back through locks.

| Operation / flag | Documented semantics | Encoded / executed | Tested | Verdict |
|---|---|---|---|---|
| **DdBlt on VRAM surfaces not in the display format** (textures, Z, render targets, P8, DXT, buffers) | Pixels in the surface's own format | `surface()` `G/ddraw.rs:500-514` uses **`pdev.mode.bpp` for every surface** | - | **WRONG**: in 32 bpp mode, `Blt(DDBLT_COLORFILL)` or a SRCCOPY between two R5G6B5 64x64 VRAM textures. The page writes 4-byte pixels, 256 bytes per row into a 128-byte block of the rectangular heap (`G/ddraw.rs:366-384`), so the colours are wrong and it overwrites the neighbouring surface's bytes. DXT: pitch = size, rows of w*4. Fix: punt unless `d3d::surface_format(local) == display_format` |
| DDBLT_COLORFILL | dwFillColor in the surface format | `G/ddraw.rs:533-535`; page fill `W/blit.ts:324-331`; GPU mirror `W/device.ts:185-193`, `W/d3d/surfaces.ts:322-346` | T "color fill" 8/16/32 | OK (display format) |
| DDBLT_ROP SRCCOPY / no-source ROPs | dwROP >> 16 = ROP3 | `G/ddraw.rs:528-552` | T copies (SRCCOPY) | OK; other ROPs untested, and caps list only SRCCOPY |
| ROPs with a pattern (DDBLTFX lpDDSPattern) | - | punted `:536-537` | - | PUNTED |
| DDBLT_KEYSRCOVERRIDE / DDBLT_KEYDESTOVERRIDE | Skip source == key / write only where dest == key | `:543-555`; `W/blit.ts:351,355` | T "source color key", "destination color key" | OK as tested |
| DDBLT_KEYSRC / DDBLT_KEYDEST (surface keys) | Keys from the surfaces | `:546-548,556-558` | - | UNTESTED-RISKY (low) |
| **Colour keys at 32 bpp compare the X byte** | Key in the surface's pixel format; X8R8G8B8 has undefined X bits | raw `d !== dstKey`, `s === srcKey` `W/blit.ts:351,355` | T fills write X = 0 | **WRONG (likely)**: X8R8G8B8 surface whose pixels carry X = 0xFF, from an app writing 0xFFRRGGBB through Lock or from a D3D readback, which copies the GPU alpha into X (`W/d3d/formats.ts:265-267`), with key 0x000000 -> nothing is transparent. Fix: compare `& 0x00FFFFFF` in 32 bpp blits from DirectDraw |
| Colour key ranges | Inclusive source and destination ranges | `ddraw.rs` advertises RGB ranges and `blit.ts` compares masked pixels | XP source range across 8/16/32 bpp and host source/destination boundaries | Verified |
| DDBLT_DDFX + DDBLTFX_MIRRORLEFTRIGHT / MIRRORUPDOWN | Mirror the source | `:560-570`; `W/blit.ts:242` | T "stretch and mirror" | OK |
| Other DDBLTFX (ROTATE*, NOTEARING, ZBUFFER*, ARITHSTRETCHY), DDBLT_ROTATIONANGLE, DDBLT_DEPTHFILL, DDBLT_ALPHA*, DDBLT_ZBUFFER* | - | punted `:561-563`, `:571-586` | - | PUNTED (NOTEARING punting is needlessly conservative) |
| Stretch / shrink | Driver defined | `W/blit.ts:239-246` | T 2x enlarge; shrink not tested | OK (no exact spec) |
| Overlapping blit within a surface | Must look as if the source were read first | snapshot `W/blit.ts:294` | T "overlapping copy" | OK |
| Clip lists (IsClipped, rOrig*, prDestRects) | **Always FALSE on Windows 2000 and later; the runtime clips** | `G/ddraw.rs:589-615` | - | OK (dead code on XP) |
| Blits from or to system memory | - | `surface()` None for SYSTEMMEMORY, NOTHANDLED | - | PUNTED |
| DdFlip | Show the target; the old front becomes busy until the flip happens | VBE Y offset `G/ddraw.rs:644-664` | T "flip" incl. 8 bpp palette | OK |
| GetFlipStatus | Completion and availability for another flip | `ddraw.rs` checks blank and frame number for CANFLIP | XP flip status and 60 Hz frame unit test | Verified |
| GetBltStatus | DD_OK when idle | DD_OK (synchronous page) | - | OK |
| WaitForVerticalBlank I_TESTVB / BLOCKBEGIN / BLOCKEND | - | `G/ddraw.rs:449-471`, page timeline `W/device.ts:297-303` | T "vertical blank and scanline" | OK (BLOCKBEGINEVENT -> UNSUPPORTED; 1M-spin timeout returns DD_OK silently) |
| GetScanLine | DDERR_VERTICALBLANKINPROGRESS during the blank | `G/ddraw.rs:473-486` | T | OK |
| Lock (READONLY or write) | Synchronize GPU pixels before CPU access | `ddraw.rs` and `d3d::access`, with immediate busy for DONOTWAIT | XP deterministic held readback and blocking retry at 16/32 bpp | Verified |
| GetDC and ReleaseDC | GDI writes are visible in later DirectDraw operations | DirectDraw and GDI share the surface | T "GetDC drawing followed by a blit" at 8, 16 and 32 bpp | OK for an offscreen surface |
| Unlock | Not hooked; write intent is recorded at Lock | - | - | OK |
| CanCreateSurface / CreateSurface (blocks for other formats, execute buffers) | - | `G/ddraw.rs:288-389` | T setup | OK |
| SetColorKey | Forwards src keys to the page for D3D | `G/ddraw.rs:401-410` | e2e render COLORKEYENABLE | OK |
| Palettes at 8 bpp | Through GDI DrvSetPalette | `G/main.rs:746-760`; HAL palette callbacks empty `G/ddraw.rs:201-206` | T "flip" at 8 bpp | OK |
| MapMemory | Share the VRAM with the process | `G/ddraw.rs:243-286` | T (locks) | OK |

## 4. Gaps in the tests (summary)

- `T/gdi.rs` has no TransparentBlt shrink, no closed StrokePath, no pattern-brush + source ROP, and no long text batch.
- `T/ddraw.rs` has no surface keys (KEYSRC/KEYDEST), no keys on surfaces with X != 0, no Blt on non-display-format VRAM
  surfaces, no GetFlipStatus, and no non-SRCCOPY ROPs.
- Nothing tests the readback timeout or the ordering of several readbacks (`web/test/gpu/d3d/surfaces.test.ts` has no
  access/fence ordering cases).

## Sources

- DrvBitBlt https://learn.microsoft.com/en-us/windows/win32/api/winddi/nf-winddi-drvbitblt
- DrvCopyBits https://learn.microsoft.com/en-us/windows/win32/api/winddi/nf-winddi-drvcopybits
- DrvStretchBlt https://learn.microsoft.com/en-us/windows/win32/api/winddi/nf-winddi-drvstretchblt
- DrvTextOut https://learn.microsoft.com/en-us/windows/win32/api/winddi/nf-winddi-drvtextout
- DrvStrokePath https://learn.microsoft.com/en-us/windows/win32/api/winddi/nf-winddi-drvstrokepath
- DrvLineTo https://learn.microsoft.com/en-us/windows/win32/api/winddi/nf-winddi-drvlineto
- DrvAlphaBlend https://learn.microsoft.com/en-us/windows/win32/api/winddi/nf-winddi-drvalphablend
- DrvTransparentBlt https://learn.microsoft.com/en-us/windows/win32/api/winddi/nf-winddi-drvtransparentblt
- DrvRealizeBrush https://learn.microsoft.com/en-us/windows/win32/api/winddi/nf-winddi-drvrealizebrush
- DrvSynchronizeSurface https://learn.microsoft.com/en-us/windows/win32/api/winddi/nf-winddi-drvsynchronizesurface
- EngModifySurface https://learn.microsoft.com/en-us/windows/win32/api/winddi/nf-winddi-engmodifysurface
- BRUSHOBJ https://learn.microsoft.com/en-us/windows/win32/api/winddi/ns-winddi-brushobj
- CLIPOBJ https://learn.microsoft.com/en-us/windows/win32/api/winddi/ns-winddi-clipobj
- XLATEOBJ https://learn.microsoft.com/en-us/windows/win32/api/winddi/ns-winddi-xlateobj
- GLYPHBITS https://learn.microsoft.com/en-us/windows/win32/api/winddi/ns-winddi-glyphbits
- LINEATTRS https://learn.microsoft.com/en-us/windows/win32/api/winddi/ns-winddi-lineattrs
- DEVINFO (GCAPS) https://learn.microsoft.com/en-us/windows/win32/api/winddi/ns-winddi-devinfo
- Ternary raster operations https://learn.microsoft.com/en-us/windows/win32/gdi/ternary-raster-operations
- DD_BLTDATA https://learn.microsoft.com/en-us/windows/win32/api/ddrawint/ns-ddrawint-dd_bltdata
- DdBlt https://learn.microsoft.com/en-us/windows/win32/api/ddrawint/nc-ddrawint-pdd_surfcb_blt
- DDBLTFX https://learn.microsoft.com/en-us/windows/win32/api/ddraw/ns-ddraw-ddbltfx
- DDCOLORKEY https://learn.microsoft.com/en-us/windows/win32/api/ddraw/ns-ddraw-ddcolorkey
- DdLock https://learn.microsoft.com/en-us/windows/win32/api/ddrawint/nc-ddrawint-pdd_surfcb_lock
- DdFlip https://learn.microsoft.com/en-us/windows/win32/api/ddrawint/nc-ddrawint-pdd_surfcb_flip
- DdGetFlipStatus https://learn.microsoft.com/en-us/windows/win32/api/ddrawint/nc-ddrawint-pdd_surfcb_getflipstatus
- DdGetBltStatus https://learn.microsoft.com/en-us/windows/win32/api/ddrawint/nc-ddrawint-pdd_surfcb_getbltstatus
- DdWaitForVerticalBlank https://learn.microsoft.com/en-us/windows/win32/api/ddrawint/nc-ddrawint-pdd_waitforverticalblank
- DdGetScanLine https://learn.microsoft.com/en-us/windows/win32/api/ddrawint/nc-ddrawint-pdd_getscanline
- DdCreateSurface https://learn.microsoft.com/en-us/windows/win32/api/ddrawint/nc-ddrawint-pdd_createsurface
