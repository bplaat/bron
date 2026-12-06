/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// Direct3D on WebGL2, for browsers whose WebGPU reads back slowly or that have none. It renders the same batches as
// WebGPU with the GLSL port of the shader, applies the fixed function state with GL calls before each draw, and reads
// render targets back into buffers behind GL fences, so the page keeps running v86 while the GPU finishes.

import { GPU_D3D_CUBE, GPU_FORMAT_RGB565 } from '../../../protocol.ts';
import { dxtBlockBytes, hasStencil, isDepth } from '../../formats.ts';
import { UNIFORM_BYTES } from '../../pipeline.ts';
import { STAGES } from '../../state.ts';
import type { Surface, Surfaces } from '../../surfaces.ts';
import {
    ColorWrite,
    type Backend,
    type ColorKey,
    type Batch,
    type Clear,
    type Draw,
    type Pass,
    type PipelineState,
    type Pixels,
    type SamplerState,
    type TextureCopy,
} from '../backend.ts';
import { DATA_WIDTH, fragment, vertex } from './shader.ts';

// The texture units: a 2D texture and cube map per stage, the vertex and index words, then one
// for creating and uploading textures, which leaves the shader's bindings alone
const CUBE_UNIT = STAGES;
const VERTEX_UNIT = STAGES * 2;
const INDEX_UNIT = VERTEX_UNIT + 1;
const WORK_UNIT = INDEX_UNIT + 1;

interface GlTexture {
    texture: WebGLTexture;
    // TEXTURE_2D or TEXTURE_CUBE_MAP
    target: number;
}

// A texture of 32-bit words for the vertex shader, DATA_WIDTH words a row
interface DataTexture {
    texture: WebGLTexture;
    rows: number;
}

export class WebGlBackend implements Backend {
    readonly name = 'WebGL2';
    readonly compressed: boolean;
    draws = 0;
    private gl: WebGL2RenderingContext;
    private s3tc: WEBGL_compressed_texture_s3tc | null;
    private anisotropic: EXT_texture_filter_anisotropic | null;
    private programs = new Map<ColorKey, { program: WebGLProgram; uniformSize: number }>();
    private zeroToOne: boolean;
    private clipDistanceBase: number | null;
    private clipPlanes = 0;
    private uniformBuffer: WebGLBuffer;
    private indexBuffer: WebGLBuffer;
    private vertexArray: WebGLVertexArrayObject;
    private copyFramebuffer: WebGLFramebuffer | null = null;
    private framebuffer: WebGLFramebuffer;
    private vertexWords: DataTexture;
    private indexWords: DataTexture;
    private white: WebGLTexture;
    private whiteCube: WebGLTexture;
    private samplers = new Map<string, WebGLSampler>();
    // Z buffers of a render target's size, Direct3D allows larger ones
    private depthTextures = new Map<Surface, { texture: GlTexture; width: number; height: number }>();
    private pixels = new Uint8Array(0);
    // Whether flat shading takes the first vertex of a primitive, else GL's last
    private firstVertex: boolean;

    // The backend on a canvas of its own, null without WebGL2
    static create() {
        if (typeof OffscreenCanvas === 'undefined') return null;
        try {
            const canvas = new OffscreenCanvas(1, 1);
            canvas.addEventListener('webglcontextlost', () => console.warn('[winxp] Direct3D: WebGL2 context lost'));
            const gl = canvas.getContext('webgl2', {
                alpha: false,
                antialias: false,
                depth: false,
                stencil: false,
                powerPreference: 'high-performance',
            });
            if (!gl) {
                console.warn('[winxp] Direct3D: no WebGL2');
                return null;
            }
            return new WebGlBackend(gl);
        } catch (error) {
            console.warn('[winxp] Direct3D: no WebGL2 renderer:', error);
            return null;
        }
    }

    constructor(gl: WebGL2RenderingContext) {
        this.gl = gl;
        this.s3tc = gl.getExtension('WEBGL_compressed_texture_s3tc');
        this.anisotropic = gl.getExtension('EXT_texture_filter_anisotropic');
        this.compressed = this.s3tc !== null;
        // Flat shading takes the first vertex's colors, like Direct3D, without the extension render() rotates them last
        const provoking = gl.getExtension('WEBGL_provoking_vertex');
        provoking?.provokingVertexWEBGL(provoking.FIRST_VERTEX_CONVENTION_WEBGL);
        this.firstVertex = provoking !== null;
        gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
        gl.pixelStorei(gl.PACK_ALIGNMENT, 1);

        const clipControl = gl.getExtension('EXT_clip_control');
        // Keep the framebuffer in VRAM row order. The extension lets Z use Direct3D's clip range directly.
        clipControl?.clipControlEXT(clipControl.LOWER_LEFT_EXT, clipControl.ZERO_TO_ONE_EXT);
        this.zeroToOne = clipControl !== null;
        const clip = gl.getExtension('WEBGL_clip_cull_distance') as {
            MAX_CLIP_DISTANCES_WEBGL: number;
            CLIP_DISTANCE0_WEBGL: number;
        } | null;
        this.clipDistanceBase =
            clip && gl.getParameter(clip.MAX_CLIP_DISTANCES_WEBGL) >= 6 ? clip.CLIP_DISTANCE0_WEBGL : null;
        try {
            this.program(null);
        } catch (error) {
            if (this.clipDistanceBase === null) throw error;
            this.clipDistanceBase = null;
            this.program(null);
        }

        this.uniformBuffer = gl.createBuffer();
        this.indexBuffer = gl.createBuffer();
        // The vertices come from the data textures, the vertex array only holds the indices
        this.vertexArray = gl.createVertexArray();
        gl.bindVertexArray(this.vertexArray);
        gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, this.indexBuffer);
        this.framebuffer = gl.createFramebuffer();
        this.vertexWords = this.dataTexture(1);
        this.indexWords = this.dataTexture(1);
        this.white = this.solid(gl.TEXTURE_2D);
        this.whiteCube = this.solid(gl.TEXTURE_CUBE_MAP);
    }

    createTexture(surface: Surface) {
        const gl = this.gl;
        const target = surface.flags & GPU_D3D_CUBE ? gl.TEXTURE_CUBE_MAP : gl.TEXTURE_2D;
        const texture = this.bind(target, gl.createTexture());
        gl.texStorage2D(
            target,
            surface.mipLevels,
            this.internalFormat(surface.gpuFormat(this.compressed)),
            Math.max(1, surface.width),
            Math.max(1, surface.height),
        );
        // Depth textures are only attachments, which sample nothing
        if (isDepth(surface.format)) {
            gl.texParameteri(target, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
            gl.texParameteri(target, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
        }
        surface.texture = { texture, target } satisfies GlTexture;
    }

    destroyTexture(surface: Surface) {
        const texture = surface.texture as GlTexture | null;
        if (texture) this.gl.deleteTexture(texture.texture);
    }

    write(surface: Surface, mip: number, face: number, data: Uint8Array, width: number, height: number) {
        const gl = this.gl;
        const { texture, target } = surface.texture as GlTexture;
        this.bind(target, texture);
        const place = target === gl.TEXTURE_CUBE_MAP ? gl.TEXTURE_CUBE_MAP_POSITIVE_X + face : target;
        const format = surface.gpuFormat(this.compressed);
        if (format.startsWith('bc')) {
            const bytes = Math.ceil(width / 4) * Math.ceil(height / 4) * dxtBlockBytes(surface.format);
            const blocks = data.subarray(0, bytes);
            gl.compressedTexSubImage2D(place, mip, 0, 0, width, height, this.internalFormat(format), blocks);
        } else if (format === 'rg8snorm') {
            const pairs = new Int8Array(data.buffer, data.byteOffset, width * height * 2);
            gl.texSubImage2D(place, mip, 0, 0, width, height, gl.RG, gl.BYTE, pairs);
        } else {
            gl.texSubImage2D(place, mip, 0, 0, width, height, gl.RGBA, gl.UNSIGNED_BYTE, data);
        }
    }

    clear(surface: Surface, [r, g, b, a]: number[]) {
        const gl = this.gl;
        this.attach(surface.texture as GlTexture, null, false);
        gl.disable(gl.SCISSOR_TEST);
        gl.colorMask(true, true, true, true);
        gl.clearColor(b, g, r, a);
        gl.clear(gl.COLOR_BUFFER_BIT);
    }

    // Copies the rows as they are, BGRA, into a buffer, which is read once the fence after the copy signals. Waiting in
    // readPixels instead would block the page and v86's timers until the GPU finished.
    read(surface: Surface, use: (pixels: Pixels) => void) {
        const gl = this.gl;
        const [width, height] = [surface.width, surface.height];
        const size = width * height * 4;
        const buffer = gl.createBuffer();
        gl.bindBuffer(gl.PIXEL_PACK_BUFFER, buffer);
        gl.bufferData(gl.PIXEL_PACK_BUFFER, size, gl.STREAM_READ);
        this.attach(surface.texture as GlTexture, null, false);
        gl.readPixels(0, 0, width, height, gl.RGBA, gl.UNSIGNED_BYTE, 0);
        gl.bindBuffer(gl.PIXEL_PACK_BUFFER, null);
        // A lost context has no fences and fails their waits, the readback then completes without pixels
        const sync = gl.fenceSync(gl.SYNC_GPU_COMMANDS_COMPLETE, 0);
        if (!sync) {
            gl.deleteBuffer(buffer);
            return null;
        }
        gl.flush();
        return new Promise<void>((resolve) => {
            const poll = () => {
                const status = gl.clientWaitSync(sync, 0, 0);
                if (status === gl.TIMEOUT_EXPIRED) {
                    setTimeout(poll);
                    return;
                }
                gl.deleteSync(sync);
                if (status !== gl.WAIT_FAILED) {
                    if (this.pixels.length < size) this.pixels = new Uint8Array(size);
                    const data = this.pixels.subarray(0, size);
                    gl.bindBuffer(gl.PIXEL_PACK_BUFFER, buffer);
                    gl.getBufferSubData(gl.PIXEL_PACK_BUFFER, 0, data);
                    gl.bindBuffer(gl.PIXEL_PACK_BUFFER, null);
                    use({ data, bytesPerRow: width * 4 });
                }
                gl.deleteBuffer(buffer);
                resolve();
            };
            setTimeout(poll);
        });
    }

    copy(source: Surface, target: Surface, regions: TextureCopy[]) {
        const { gl } = this;
        this.attach(target.texture as GlTexture, null, false);
        this.copyFramebuffer ??= gl.createFramebuffer();
        gl.bindFramebuffer(gl.READ_FRAMEBUFFER, this.copyFramebuffer);
        gl.framebufferTexture2D(
            gl.READ_FRAMEBUFFER,
            gl.COLOR_ATTACHMENT0,
            gl.TEXTURE_2D,
            (source.texture as GlTexture).texture,
            0,
        );
        gl.disable(gl.SCISSOR_TEST);
        for (const {
            src: [sx, sy],
            dst: [dx, dy],
            size: [w, h],
        } of regions) {
            gl.blitFramebuffer(sx, sy, sx + w, sy + h, dx, dy, dx + w, dy + h, gl.COLOR_BUFFER_BIT, gl.NEAREST);
        }
        gl.framebufferTexture2D(gl.READ_FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, null, 0);
    }

    presenter(canvas: HTMLCanvasElement) {
        const { gl } = this;
        const offscreen = gl.canvas;
        const context = canvas.getContext('bitmaprenderer');
        if (!context || !(offscreen instanceof OffscreenCanvas)) return null;
        const program = this.linkProgram(
            /* glsl */ `#version 300 es
            void main() {
                vec2 xy = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2)) * 2.0 - 1.0;
                gl_Position = vec4(xy, 0.0, 1.0);
            }`,
            /* glsl */ `#version 300 es
            precision highp float;
            precision highp int;
            uniform sampler2D source;
            uniform bool rgb565;
            out vec4 shown;
            void main() {
                ivec2 at = ivec2(gl_FragCoord.xy);
                at.y = textureSize(source, 0).y - 1 - at.y;
                vec3 rgb = texelFetch(source, at, 0).bgr;
                if (rgb565) {
                    uvec3 bits = uvec3(round(rgb * 255.0)) >> uvec3(3, 2, 3);
                    rgb = vec3((bits << uvec3(3, 2, 3)) | (bits >> uvec3(2, 4, 2))) / 255.0;
                }
                shown = vec4(rgb, 1.0);
            }`,
        );
        const rgb565 = gl.getUniformLocation(program, 'rgb565');
        return (surface: Surface) => {
            if (offscreen.width !== surface.width) offscreen.width = surface.width;
            if (offscreen.height !== surface.height) offscreen.height = surface.height;
            gl.bindFramebuffer(gl.FRAMEBUFFER, null);
            this.setClipPlanes(0);
            gl.viewport(0, 0, surface.width, surface.height);
            for (const flag of [gl.SCISSOR_TEST, gl.CULL_FACE, gl.DEPTH_TEST, gl.STENCIL_TEST, gl.BLEND])
                gl.disable(flag);
            gl.colorMask(true, true, true, true);
            gl.useProgram(program);
            gl.uniform1i(rgb565, Number(surface.format === GPU_FORMAT_RGB565));
            gl.activeTexture(gl.TEXTURE0);
            gl.bindTexture(gl.TEXTURE_2D, (surface.texture as GlTexture).texture);
            gl.bindSampler(0, null);
            gl.drawArrays(gl.TRIANGLES, 0, 3);
            if (canvas.width !== surface.width) canvas.width = surface.width;
            if (canvas.height !== surface.height) canvas.height = surface.height;
            context.transferFromImageBitmap(offscreen.transferToImageBitmap());
        };
    }

    render({ passes, uniforms, vertices, indices }: Batch, surfaces: Surfaces) {
        const gl = this.gl;
        if (!this.firstVertex) indices = firstVertexLast(passes, indices);
        gl.bindVertexArray(this.vertexArray);
        gl.bindBuffer(gl.UNIFORM_BUFFER, this.uniformBuffer);
        gl.bufferData(gl.UNIFORM_BUFFER, uniforms, gl.STREAM_DRAW);
        gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, indices, gl.STREAM_DRAW);
        this.vertexWords = this.upload(this.vertexWords, vertices, VERTEX_UNIT);
        this.indexWords = this.upload(this.indexWords, indices, INDEX_UNIT);
        for (const pass of passes) {
            const target = surfaces.gpuTexture(pass.target) as GlTexture | null;
            if (!target) continue;
            const zbuffer = pass.zbuffer ? this.depthTexture(pass.zbuffer, pass.target, surfaces) : null;
            this.attach(target, zbuffer, pass.zbuffer !== null && hasStencil(pass.zbuffer.format));
            gl.enable(gl.SCISSOR_TEST);
            let applied: string | null = null;
            for (const item of pass.items) {
                if (item.type === 'clear') {
                    this.clearRects(item);
                    applied = null;
                    continue;
                }
                const key = `${item.pipeline.key}:${item.stencilRef}`;
                if (key !== applied) {
                    this.apply(item.pipeline, item.stencilRef);
                    applied = key;
                }
                this.draw(item, surfaces);
            }
        }
    }

    prune(alive: Set<Surface>) {
        for (const [zbuffer, depth] of this.depthTextures)
            if (!alive.has(zbuffer)) {
                this.gl.deleteTexture(depth.texture.texture);
                this.depthTextures.delete(zbuffer);
            }
    }

    private program(key: ColorKey) {
        const cached = this.programs.get(key);
        if (cached) return cached;
        const { gl } = this;
        const program = this.link(key);
        const block = gl.getUniformBlockIndex(program, 'Uniforms');
        gl.uniformBlockBinding(program, block, 0);
        const uniformSize = gl.getActiveUniformBlockParameter(program, block, gl.UNIFORM_BLOCK_DATA_SIZE);
        // Each draw's uniforms start UNIFORM_BYTES apart, which binding ranges must be aligned to
        const alignment = gl.getParameter(gl.UNIFORM_BUFFER_OFFSET_ALIGNMENT);
        if (UNIFORM_BYTES % alignment || uniformSize > UNIFORM_BYTES)
            throw new Error(`uniforms need an alignment of ${alignment} and ${uniformSize} bytes`);
        gl.useProgram(program);
        const unit = (name: string, value: number) => gl.uniform1i(gl.getUniformLocation(program, name), value);
        for (let i = 0; i < STAGES; i++) {
            unit(`t${i}`, i);
            unit(`c${i}`, CUBE_UNIT + i);
        }
        unit('vb', VERTEX_UNIT);
        unit('ib', INDEX_UNIT);

        const entry = { program, uniformSize };
        this.programs.set(key, entry);
        return entry;
    }

    private link(key: ColorKey) {
        const native = this.clipDistanceBase !== null;
        return this.linkProgram(vertex(this.zeroToOne, native), fragment(key, native));
    }

    private linkProgram(vs: string, fs: string) {
        const { gl } = this;
        const program = gl.createProgram();
        for (const [type, source] of [
            [gl.VERTEX_SHADER, vs],
            [gl.FRAGMENT_SHADER, fs],
        ] as const) {
            const shader = gl.createShader(type)!;
            gl.shaderSource(shader, source);
            gl.compileShader(shader);
            if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(shader) ?? '');
            gl.attachShader(program, shader);
            gl.deleteShader(shader);
        }
        gl.linkProgram(program);
        if (!gl.getProgramParameter(program, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(program) ?? '');
        return program;
    }

    // A white texture for stages without one
    private solid(target: number) {
        const gl = this.gl;
        const texture = this.bind(target, gl.createTexture());
        gl.texStorage2D(target, 1, gl.RGBA8, 1, 1);
        const white = new Uint8Array([255, 255, 255, 255]);
        const faces = target === gl.TEXTURE_CUBE_MAP ? 6 : 1;
        for (let face = 0; face < faces; face++) {
            const place = faces === 6 ? gl.TEXTURE_CUBE_MAP_POSITIVE_X + face : target;
            gl.texSubImage2D(place, 0, 0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, white);
        }
        return texture;
    }

    // Binds a texture on the work unit
    private bind(target: number, texture: WebGLTexture) {
        this.gl.activeTexture(this.gl.TEXTURE0 + WORK_UNIT);
        this.gl.bindTexture(target, texture);
        return texture;
    }

    private dataTexture(rows: number): DataTexture {
        const gl = this.gl;
        const texture = this.bind(gl.TEXTURE_2D, gl.createTexture());
        gl.texStorage2D(gl.TEXTURE_2D, 1, gl.R32UI, DATA_WIDTH, rows);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
        return { texture, rows };
    }

    // Puts words into a data texture on a unit, grown by doubling its rows
    private upload(current: DataTexture, words: Uint32Array, unit: number) {
        const gl = this.gl;
        const rows = Math.max(1, Math.ceil(words.length / DATA_WIDTH));
        let data = current;
        if (rows > current.rows) {
            gl.deleteTexture(current.texture);
            let grown = current.rows;
            while (grown < rows) grown *= 2;
            data = this.dataTexture(grown);
        }
        // Whole rows: the batch's storage past its words when it has them, else a padded copy
        let padded: Uint32Array;
        if (words.buffer.byteLength - words.byteOffset >= rows * DATA_WIDTH * 4) {
            padded = new Uint32Array(words.buffer, words.byteOffset, rows * DATA_WIDTH);
        } else {
            padded = new Uint32Array(rows * DATA_WIDTH);
            padded.set(words);
        }
        gl.activeTexture(gl.TEXTURE0 + unit);
        gl.bindTexture(gl.TEXTURE_2D, data.texture);
        gl.bindSampler(unit, null);
        gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, DATA_WIDTH, rows, gl.RED_INTEGER, gl.UNSIGNED_INT, padded);
        return data;
    }

    // Sets the framebuffer's attachments: the top level of a render target, and a Z buffer with or without stencil
    private attach(color: GlTexture, depth: GlTexture | null, stencil: boolean) {
        const gl = this.gl;
        const place = color.target === gl.TEXTURE_CUBE_MAP ? gl.TEXTURE_CUBE_MAP_POSITIVE_X : gl.TEXTURE_2D;
        gl.bindFramebuffer(gl.FRAMEBUFFER, this.framebuffer);
        gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, place, color.texture, 0);
        gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.DEPTH_STENCIL_ATTACHMENT, gl.TEXTURE_2D, null, 0);
        if (depth) {
            const attachment = stencil ? gl.DEPTH_STENCIL_ATTACHMENT : gl.DEPTH_ATTACHMENT;
            gl.framebufferTexture2D(gl.FRAMEBUFFER, attachment, gl.TEXTURE_2D, depth.texture, 0);
        }
    }

    // The Z buffer as an attachment of the render target's size
    private depthTexture(zbuffer: Surface, target: Surface, surfaces: Surfaces) {
        if (zbuffer.width === target.width && zbuffer.height === target.height)
            return surfaces.gpuTexture(zbuffer) as GlTexture | null;
        const gl = this.gl;
        let depth = this.depthTextures.get(zbuffer);
        if (depth?.width !== target.width || depth.height !== target.height) {
            if (depth) gl.deleteTexture(depth.texture.texture);
            const texture = this.bind(gl.TEXTURE_2D, gl.createTexture());
            const format = this.internalFormat(zbuffer.gpuFormat(false));
            gl.texStorage2D(gl.TEXTURE_2D, 1, format, target.width, target.height);
            depth = { texture: { texture, target: gl.TEXTURE_2D }, width: target.width, height: target.height };
            this.depthTextures.set(zbuffer, depth);
        }
        return depth.texture;
    }

    private clearRects(item: Clear) {
        const gl = this.gl;
        const color = item.writeMask !== 0;
        const depth = item.depthStencil?.depthWriteEnabled === true;
        const stencil = (item.depthStencil?.stencilWriteMask ?? 0) !== 0;
        gl.colorMask(color, color, color, color);
        gl.depthMask(depth);
        gl.stencilMask(0xff);
        const [r, g, b, a] = item.color;
        gl.clearColor(b, g, r, a);
        gl.clearDepth(item.depth);
        gl.clearStencil(item.stencil);
        const bits =
            (color ? gl.COLOR_BUFFER_BIT : 0) |
            (depth ? gl.DEPTH_BUFFER_BIT : 0) |
            (stencil ? gl.STENCIL_BUFFER_BIT : 0);
        for (const [x, y, w, h] of item.rects) {
            gl.scissor(x, y, w, h);
            gl.clear(bits);
        }
    }

    // The fixed function state of a draw. Positions are flipped in Y, which turns the winding around.
    private apply(state: PipelineState, stencilRef: number) {
        const gl = this.gl;
        const toggle = (capability: number, on: boolean) => (on ? gl.enable(capability) : gl.disable(capability));
        toggle(gl.BLEND, state.blend !== undefined);
        if (state.blend) {
            const { operation = 'add', srcFactor = 'one', dstFactor = 'zero' } = state.blend.color;
            gl.blendEquation(this.blendOperation(operation));
            gl.blendFunc(this.blendFactor(srcFactor), this.blendFactor(dstFactor));
        }
        // Red and blue swap places in the BGRA render targets
        const mask = state.writeMask;
        gl.colorMask(
            (mask & ColorWrite.BLUE) !== 0,
            (mask & ColorWrite.GREEN) !== 0,
            (mask & ColorWrite.RED) !== 0,
            (mask & ColorWrite.ALPHA) !== 0,
        );
        toggle(gl.CULL_FACE, state.cullMode !== 'none');
        gl.cullFace(gl.BACK);
        gl.frontFace(state.frontFace === 'cw' ? gl.CCW : gl.CW);
        const ds = state.depthStencil;
        toggle(gl.DEPTH_TEST, ds !== undefined);
        gl.depthMask(ds?.depthWriteEnabled === true);
        if (ds) gl.depthFunc(this.compare(ds.depthCompare ?? 'always'));
        const face = ds?.stencilFront;
        toggle(gl.STENCIL_TEST, face?.compare !== undefined);
        if (ds && face?.compare) {
            gl.stencilFunc(this.compare(face.compare), stencilRef, ds.stencilReadMask ?? 0xff);
            const op = (value: GPUStencilOperation | undefined) => this.stencilOperation(value ?? 'keep');
            gl.stencilOp(op(face.failOp), op(face.depthFailOp), op(face.passOp));
            gl.stencilMask(ds.stencilWriteMask ?? 0xff);
        }
        const [bias, slope] = [ds?.depthBias ?? 0, ds?.depthBiasSlopeScale ?? 0];
        toggle(gl.POLYGON_OFFSET_FILL, bias !== 0 || slope !== 0);
        gl.polygonOffset(slope, bias);
    }

    private setClipPlanes(mask: number) {
        const first = this.clipDistanceBase;
        if (first === null || this.clipPlanes === mask) return;
        const { gl } = this;
        const changed = this.clipPlanes ^ mask;
        for (let i = 0; i < 6; i++) {
            const bit = 1 << i;
            if (!(changed & bit)) continue;
            if (mask & bit) gl.enable(first + i);
            else gl.disable(first + i);
        }
        this.clipPlanes = mask;
    }

    private draw(item: Draw, surfaces: Surfaces) {
        const gl = this.gl;
        this.setClipPlanes(item.clipPlanes);
        const { program, uniformSize } = this.program(item.colorKey);
        gl.useProgram(program);
        for (let i = 0; i < STAGES; i++) {
            const surface = item.textures[i];
            const cube = surface !== null && (surface.flags & GPU_D3D_CUBE) !== 0;
            const texture = surface && (surfaces.gpuTexture(surface) as GlTexture | null);
            // Stage 0's color key mask takes the unit of the other dimension, white without one
            const key = i === 0 ? item.colorKey : null;
            const mask = key && (surfaces.gpuTexture(surface!, true) as GlTexture | null)?.texture;
            const sampler = this.sampler(item.samplers[i]);
            gl.activeTexture(gl.TEXTURE0 + i);
            if (key === 'cube') gl.bindTexture(gl.TEXTURE_CUBE_MAP, mask || this.whiteCube);
            else gl.bindTexture(gl.TEXTURE_2D, (!cube && texture?.texture) || this.white);
            gl.bindSampler(i, sampler);
            gl.activeTexture(gl.TEXTURE0 + CUBE_UNIT + i);
            if (key === '2d') gl.bindTexture(gl.TEXTURE_2D, mask || this.white);
            else gl.bindTexture(gl.TEXTURE_CUBE_MAP, (cube && texture?.texture) || this.whiteCube);
            gl.bindSampler(CUBE_UNIT + i, sampler);
        }
        gl.bindBufferRange(gl.UNIFORM_BUFFER, 0, this.uniformBuffer, item.uniform * 4, uniformSize);
        const [x, y, w, h, near, far] = item.viewport;
        gl.viewport(x, y, w, h);
        gl.depthRange(near, far);
        gl.scissor(...item.scissor);
        // Points are quads of six vertices, the shader reads their indices itself
        const kind = item.pipeline.kind;
        if (kind === 'point') gl.drawArrays(gl.TRIANGLES, 0, item.indexCount * 6);
        else {
            const mode = kind === 'line' ? gl.LINES : gl.TRIANGLES;
            if (item.wrap) gl.drawArrays(mode, 0, item.indexCount);
            else gl.drawElements(mode, item.indexCount, gl.UNSIGNED_INT, item.firstIndex * 4);
        }
    }

    private sampler({ key, descriptor: d }: SamplerState) {
        let sampler = this.samplers.get(key);
        if (sampler) return sampler;
        const gl = this.gl;
        sampler = gl.createSampler();
        const address = (mode: GPUAddressMode | undefined) =>
            mode === 'repeat' ? gl.REPEAT : mode === 'mirror-repeat' ? gl.MIRRORED_REPEAT : gl.CLAMP_TO_EDGE;
        gl.samplerParameteri(sampler, gl.TEXTURE_WRAP_S, address(d.addressModeU));
        gl.samplerParameteri(sampler, gl.TEXTURE_WRAP_T, address(d.addressModeV));
        gl.samplerParameteri(sampler, gl.TEXTURE_WRAP_R, address(d.addressModeW));
        gl.samplerParameteri(sampler, gl.TEXTURE_MAG_FILTER, d.magFilter === 'linear' ? gl.LINEAR : gl.NEAREST);
        const linear = d.minFilter === 'linear';
        const min =
            d.mipmapFilter === 'linear'
                ? linear
                    ? gl.LINEAR_MIPMAP_LINEAR
                    : gl.NEAREST_MIPMAP_LINEAR
                : linear
                  ? gl.LINEAR_MIPMAP_NEAREST
                  : gl.NEAREST_MIPMAP_NEAREST;
        gl.samplerParameteri(sampler, gl.TEXTURE_MIN_FILTER, min);
        gl.samplerParameterf(sampler, gl.TEXTURE_MIN_LOD, d.lodMinClamp ?? 0);
        gl.samplerParameterf(sampler, gl.TEXTURE_MAX_LOD, d.lodMaxClamp ?? 32);
        if (this.anisotropic && (d.maxAnisotropy ?? 1) > 1)
            gl.samplerParameterf(sampler, this.anisotropic.TEXTURE_MAX_ANISOTROPY_EXT, d.maxAnisotropy!);
        this.samplers.set(key, sampler);
        return sampler;
    }

    private internalFormat(format: GPUTextureFormat) {
        const gl = this.gl;
        const s3tc = this.s3tc;
        switch (format) {
            case 'rg8snorm':
                return gl.RG8_SNORM;
            case 'bc1-rgba-unorm':
                return s3tc!.COMPRESSED_RGBA_S3TC_DXT1_EXT;
            case 'bc2-rgba-unorm':
                return s3tc!.COMPRESSED_RGBA_S3TC_DXT3_EXT;
            case 'bc3-rgba-unorm':
                return s3tc!.COMPRESSED_RGBA_S3TC_DXT5_EXT;
            case 'depth16unorm':
                return gl.DEPTH_COMPONENT16;
            case 'depth24plus':
                return gl.DEPTH_COMPONENT24;
            case 'depth24plus-stencil8':
                return gl.DEPTH24_STENCIL8;
            default:
                return gl.RGBA8;
        }
    }

    private compare(compare: GPUCompareFunction) {
        const gl = this.gl;
        return {
            never: gl.NEVER,
            less: gl.LESS,
            equal: gl.EQUAL,
            'less-equal': gl.LEQUAL,
            greater: gl.GREATER,
            'not-equal': gl.NOTEQUAL,
            'greater-equal': gl.GEQUAL,
            always: gl.ALWAYS,
        }[compare];
    }

    private stencilOperation(operation: GPUStencilOperation) {
        const gl = this.gl;
        return {
            keep: gl.KEEP,
            zero: gl.ZERO,
            replace: gl.REPLACE,
            invert: gl.INVERT,
            'increment-clamp': gl.INCR,
            'decrement-clamp': gl.DECR,
            'increment-wrap': gl.INCR_WRAP,
            'decrement-wrap': gl.DECR_WRAP,
        }[operation];
    }

    private blendOperation(operation: GPUBlendOperation) {
        const gl = this.gl;
        return {
            add: gl.FUNC_ADD,
            subtract: gl.FUNC_SUBTRACT,
            'reverse-subtract': gl.FUNC_REVERSE_SUBTRACT,
            min: gl.MIN,
            max: gl.MAX,
        }[operation];
    }

    private blendFactor(factor: GPUBlendFactor) {
        const gl = this.gl;
        const factors: Partial<Record<GPUBlendFactor, number>> = {
            zero: gl.ZERO,
            one: gl.ONE,
            src: gl.SRC_COLOR,
            'one-minus-src': gl.ONE_MINUS_SRC_COLOR,
            'src-alpha': gl.SRC_ALPHA,
            'one-minus-src-alpha': gl.ONE_MINUS_SRC_ALPHA,
            'dst-alpha': gl.DST_ALPHA,
            'one-minus-dst-alpha': gl.ONE_MINUS_DST_ALPHA,
            dst: gl.DST_COLOR,
            'one-minus-dst': gl.ONE_MINUS_DST_COLOR,
            'src-alpha-saturated': gl.SRC_ALPHA_SATURATE,
        };
        return factors[factor] ?? gl.ONE;
    }
}

// Rotates the vertices of flat shaded triangles and lines so that their first comes last, which GL takes the flat
// colors of; the winding stays the same
function firstVertexLast(passes: Pass[], indices: Uint32Array) {
    let rotated: Uint32Array | null = null;
    for (const pass of passes)
        for (const item of pass.items) {
            if (item.type !== 'draw' || !item.flat || item.pipeline.kind === 'point') continue;
            rotated ??= indices.slice();
            const size = item.pipeline.kind === 'line' ? 2 : 3;
            const end = item.firstIndex + item.indexCount;
            for (let i = item.firstIndex; i + size <= end; i += size) {
                const first = rotated[i];
                rotated.copyWithin(i, i + 1, i + size);
                rotated[i + size - 1] = first;
            }
        }
    return rotated ?? indices;
}
