/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#include <android/log.h>
#include <android/native_activity.h>
#include <stdint.h>

static void draw(ANativeActivity* activity, ANativeWindow* window) {
    (void)activity;
    ANativeWindow_setBuffersGeometry(window, 0, 0, WINDOW_FORMAT_RGBA_8888);
    ANativeWindow_Buffer buffer;
    if (ANativeWindow_lock(window, &buffer, NULL) != 0) {
        return;
    }
    uint32_t* pixels = buffer.bits;
    for (int32_t y = 0; y < buffer.height; y++) {
        for (int32_t x = 0; x < buffer.width; x++) {
            uint32_t red = (uint32_t)(x * 255 / buffer.width);
            uint32_t green = (uint32_t)(y * 255 / buffer.height);
            pixels[y * buffer.stride + x] = 0xff800000 | green << 8 | red;
        }
    }
    ANativeWindow_unlockAndPost(window);
}

// The entry point of the app
void ANativeActivity_onCreate(ANativeActivity* activity, void* state, size_t state_size) {
    (void)state;
    (void)state_size;
    __android_log_print(ANDROID_LOG_INFO, "hello", "Hello from C!");
    activity->callbacks->onNativeWindowCreated = draw;
}
