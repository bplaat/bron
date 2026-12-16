/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::ffi::c_void;
use std::sync::OnceLock;

use objc2_core_foundation::{CGPoint, CGRect};

pub(super) type CGContextRef = *mut c_void;
pub(super) type CFTypeRef = *const c_void;
pub(super) type CFStringRef = *const c_void;
pub(super) type CFDictionaryRef = *const c_void;
pub(super) type CTFontRef = *const c_void;

pub(super) const K_CF_COMPARE_CASE_INSENSITIVE: usize = 1;
pub(super) const K_CT_FONT_UI_FONT_SYSTEM: u32 = 2;
pub(super) const K_CT_FONT_BOLD_TRAIT: u32 = 1 << 1;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    pub(super) fn CGContextSaveGState(context: CGContextRef);
    pub(super) fn CGContextRestoreGState(context: CGContextRef);
    pub(super) fn CGContextFlush(context: CGContextRef);
    pub(super) fn CGContextClearRect(context: CGContextRef, rect: CGRect);
    pub(super) fn CGContextFillRect(context: CGContextRef, rect: CGRect);
    pub(super) fn CGContextSetFillColorSpace(context: CGContextRef, space: *mut c_void);
    pub(super) fn CGContextSetStrokeColorSpace(context: CGContextRef, space: *mut c_void);
    pub(super) fn CGContextSetFillColor(context: CGContextRef, components: *const f64);
    pub(super) fn CGContextSetStrokeColor(context: CGContextRef, components: *const f64);
    pub(super) fn CGContextSetLineWidth(context: CGContextRef, width: f64);
    pub(super) fn CGContextSetLineCap(context: CGContextRef, cap: i32);
    pub(super) fn CGContextSetLineJoin(context: CGContextRef, join: i32);
    pub(super) fn CGContextBeginPath(context: CGContextRef);
    pub(super) fn CGContextClosePath(context: CGContextRef);
    pub(super) fn CGContextMoveToPoint(context: CGContextRef, x: f64, y: f64);
    pub(super) fn CGContextAddLineToPoint(context: CGContextRef, x: f64, y: f64);
    pub(super) fn CGContextAddRect(context: CGContextRef, rect: CGRect);
    pub(super) fn CGContextAddQuadCurveToPoint(
        context: CGContextRef,
        cpx: f64,
        cpy: f64,
        x: f64,
        y: f64,
    );
    pub(super) fn CGContextAddCurveToPoint(
        context: CGContextRef,
        cp1x: f64,
        cp1y: f64,
        cp2x: f64,
        cp2y: f64,
        x: f64,
        y: f64,
    );
    pub(super) fn CGContextFillPath(context: CGContextRef);
    pub(super) fn CGContextStrokePath(context: CGContextRef);
    pub(super) fn CGContextClip(context: CGContextRef);
    pub(super) fn CGContextAddPath(context: CGContextRef, path: *mut c_void);
    pub(super) fn CGPathCreateMutable() -> *mut c_void;
    pub(super) fn CGPathMoveToPoint(path: *mut c_void, transform: *const c_void, x: f64, y: f64);
    pub(super) fn CGPathAddLineToPoint(path: *mut c_void, transform: *const c_void, x: f64, y: f64);
    pub(super) fn CGPathAddQuadCurveToPoint(
        path: *mut c_void,
        transform: *const c_void,
        cpx: f64,
        cpy: f64,
        x: f64,
        y: f64,
    );
    #[allow(clippy::too_many_arguments)]
    pub(super) fn CGPathAddCurveToPoint(
        path: *mut c_void,
        transform: *const c_void,
        cp1x: f64,
        cp1y: f64,
        cp2x: f64,
        cp2y: f64,
        x: f64,
        y: f64,
    );
    pub(super) fn CGPathCloseSubpath(path: *mut c_void);
    pub(super) fn CGPathRelease(path: *mut c_void);
    pub(super) fn CGContextClipToRect(context: CGContextRef, rect: CGRect);
    pub(super) fn CGContextTranslateCTM(context: CGContextRef, x: f64, y: f64);
    pub(super) fn CGContextScaleCTM(context: CGContextRef, x: f64, y: f64);
    pub(super) fn CGContextConcatCTM(context: CGContextRef, transform: CGAffineTransform);
    pub(super) fn CGContextGetCTM(context: CGContextRef) -> CGAffineTransform;
    pub(super) fn CGAffineTransformInvert(transform: CGAffineTransform) -> CGAffineTransform;
    pub(super) fn CGAffineTransformConcat(
        t1: CGAffineTransform,
        t2: CGAffineTransform,
    ) -> CGAffineTransform;
}

#[derive(Clone, Copy)]
#[repr(C)]
pub(super) struct CGAffineTransform {
    pub(super) a: f64,
    pub(super) b: f64,
    pub(super) c: f64,
    pub(super) d: f64,
    pub(super) tx: f64,
    pub(super) ty: f64,
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    static kCGColorSpaceSRGB: CFStringRef;
    fn CGColorSpaceCreateWithName(name: CFStringRef) -> *mut c_void;
    pub(super) fn CGBitmapContextCreate(
        data: *mut c_void,
        width: usize,
        height: usize,
        bits_per_component: usize,
        bytes_per_row: usize,
        space: *mut c_void,
        bitmap_info: u32,
    ) -> CGContextRef;
    pub(super) fn CGBitmapContextCreateImage(context: CGContextRef) -> *mut c_void;
    pub(super) fn CGContextRelease(context: CGContextRef);
    pub(super) fn CGContextGetTextMatrix(context: CGContextRef) -> CGAffineTransform;
    pub(super) fn CGContextSetTextMatrix(context: CGContextRef, transform: CGAffineTransform);
    pub(super) fn CGContextSetTextPosition(context: CGContextRef, x: f64, y: f64);
    pub(super) fn CGContextEOFillPath(context: CGContextRef);
    pub(super) fn CGContextEOClip(context: CGContextRef);
    pub(super) fn CGContextReplacePathWithStrokedPath(context: CGContextRef);
    pub(super) fn CGContextGetClipBoundingBox(context: CGContextRef) -> CGRect;
    pub(super) fn CGContextSetMiterLimit(context: CGContextRef, limit: f64);
    pub(super) fn CGContextSetLineDash(
        context: CGContextRef,
        phase: f64,
        lengths: *const f64,
        count: usize,
    );
    pub(super) fn CGContextSetAlpha(context: CGContextRef, alpha: f64);
    pub(super) fn CGContextSetBlendMode(context: CGContextRef, mode: i32);
    pub(super) fn CGContextBeginTransparencyLayer(context: CGContextRef, info: CFDictionaryRef);
    pub(super) fn CGContextEndTransparencyLayer(context: CGContextRef);
    pub(super) fn CGGradientCreateWithColorComponents(
        space: *mut c_void,
        components: *const f64,
        locations: *const f64,
        count: usize,
    ) -> *mut c_void;
    pub(super) fn CGGradientRelease(gradient: *mut c_void);
    pub(super) fn CGContextDrawLinearGradient(
        context: CGContextRef,
        gradient: *mut c_void,
        start: CGPoint,
        end: CGPoint,
        options: u32,
    );
    pub(super) fn CGContextDrawRadialGradient(
        context: CGContextRef,
        gradient: *mut c_void,
        start_center: CGPoint,
        start_radius: f64,
        end_center: CGPoint,
        end_radius: f64,
        options: u32,
    );
    pub(super) fn CGDataProviderCreateWithData(
        info: *mut c_void,
        data: *const c_void,
        size: usize,
        release: unsafe extern "C" fn(*mut c_void, *const c_void, usize),
    ) -> *mut c_void;
    pub(super) fn CGDataProviderRelease(provider: *mut c_void);
    pub(super) fn CGImageCreate(
        width: usize,
        height: usize,
        bits_per_component: usize,
        bits_per_pixel: usize,
        bytes_per_row: usize,
        space: *mut c_void,
        bitmap_info: u32,
        provider: *mut c_void,
        decode: *const f64,
        should_interpolate: bool,
        intent: i32,
    ) -> *mut c_void;
    pub(super) fn CGImageRelease(image: *mut c_void);
    pub(super) fn CGImageCreateWithImageInRect(image: *mut c_void, rect: CGRect) -> *mut c_void;
    pub(super) fn CGContextDrawImage(context: CGContextRef, rect: CGRect, image: *mut c_void);
    pub(super) fn CGContextSetInterpolationQuality(context: CGContextRef, quality: i32);
}

pub(super) const K_CG_GRADIENT_DRAWS_BEFORE_START: u32 = 1;
pub(super) const K_CG_GRADIENT_DRAWS_AFTER_END: u32 = 2;
pub(super) const K_CG_INTERPOLATION_NONE: i32 = 1;
pub(super) const K_CG_INTERPOLATION_HIGH: i32 = 3;
pub(super) const K_CG_IMAGE_ALPHA_PREMULTIPLIED_FIRST: u32 = 2;
pub(super) const K_CG_BITMAP_BYTE_ORDER_32_LITTLE: u32 = 2 << 12;

/// Returns the shared sRGB color space. Pixels and colors in it are matched to the display,
/// unlike the device RGB space.
pub(super) fn srgb_color_space() -> *mut c_void {
    struct Space(*mut c_void);
    // Core Graphics color spaces are immutable and may be used from any thread.
    unsafe impl Send for Space {}
    unsafe impl Sync for Space {}
    static SPACE: OnceLock<Space> = OnceLock::new();
    SPACE
        .get_or_init(|| {
            let space = unsafe { CGColorSpaceCreateWithName(kCGColorSpaceSRGB) };
            assert!(!space.is_null(), "Could not create sRGB color space");
            Space(space)
        })
        .0
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    pub(super) static kCFBooleanTrue: CFTypeRef;
    pub(super) static kCFTypeDictionaryKeyCallBacks: c_void;
    pub(super) static kCFTypeDictionaryValueCallBacks: c_void;
    pub(super) fn CFStringCompare(a: CFStringRef, b: CFStringRef, options: usize) -> isize;
    pub(super) fn CFDictionaryCreate(
        allocator: *const c_void,
        keys: *const CFTypeRef,
        values: *const CFTypeRef,
        count: isize,
        key_callbacks: *const c_void,
        value_callbacks: *const c_void,
    ) -> CFDictionaryRef;
    #[cfg(test)]
    pub(super) fn CFDictionaryGetValue(dictionary: CFDictionaryRef, key: CFTypeRef) -> CFTypeRef;
    pub(super) fn CFAttributedStringCreate(
        allocator: *const c_void,
        string: CFStringRef,
        attributes: CFDictionaryRef,
    ) -> CFTypeRef;
}

#[link(name = "CoreText", kind = "framework")]
unsafe extern "C" {
    pub(super) static kCTFontAttributeName: CFStringRef;
    pub(super) static kCTForegroundColorFromContextAttributeName: CFStringRef;
    pub(super) fn CTFontCreateWithName(
        name: CFStringRef,
        size: f64,
        matrix: *const CGAffineTransform,
    ) -> CTFontRef;
    pub(super) fn CTFontCreateUIFontForLanguage(
        font_type: u32,
        size: f64,
        language: CFStringRef,
    ) -> CTFontRef;
    pub(super) fn CTFontCreateCopyWithSymbolicTraits(
        font: CTFontRef,
        size: f64,
        matrix: *const CGAffineTransform,
        value: u32,
        mask: u32,
    ) -> CTFontRef;
    pub(super) fn CTFontCopyFamilyName(font: CTFontRef) -> CFStringRef;
    pub(super) fn CTFontCopyFullName(font: CTFontRef) -> CFStringRef;
    pub(super) fn CTFontCopyPostScriptName(font: CTFontRef) -> CFStringRef;
    pub(super) fn CTFontGetAscent(font: CTFontRef) -> f64;
    pub(super) fn CTFontGetDescent(font: CTFontRef) -> f64;
    #[cfg(test)]
    pub(super) fn CTFontGetSize(font: CTFontRef) -> f64;
    #[cfg(test)]
    pub(super) fn CTFontGetSymbolicTraits(font: CTFontRef) -> u32;
    pub(super) fn CTLineCreateWithAttributedString(string: CFTypeRef) -> CFTypeRef;
    pub(super) fn CTLineGetTypographicBounds(
        line: CFTypeRef,
        ascent: *mut f64,
        descent: *mut f64,
        leading: *mut f64,
    ) -> f64;
    pub(super) fn CTLineDraw(line: CFTypeRef, context: CGContextRef);
    pub(super) fn CTLineGetBoundsWithOptions(line: CFTypeRef, options: usize) -> CGRect;
}

#[cfg(all(feature = "window", target_os = "macos"))]
pub(super) const K_CA_LAYER_WIDTH_SIZABLE: u32 = 2;
#[cfg(all(feature = "window", target_os = "macos"))]
pub(super) const K_CA_LAYER_HEIGHT_SIZABLE: u32 = 16;
