/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

#include <stdint.h>

#define SIZE 256

// Implemented in Rust
int32_t rust_add(int32_t a, int32_t b);

// Implemented in index.html
extern void set_status(const char* text, int32_t length);

static uint32_t pixels[SIZE * SIZE];

__attribute__((export_name("draw"))) uint32_t* draw(int32_t time) {
    for (int32_t y = 0; y < SIZE; y++) {
        for (int32_t x = 0; x < SIZE; x++) {
            uint32_t red = (uint32_t)rust_add(x, time) & 0xff;
            uint32_t green = (uint32_t)(y - time) & 0xff;
            uint32_t blue = (uint32_t)(x ^ y) & 0xff;
            pixels[y * SIZE + x] = 0xff000000 | blue << 16 | green << 8 | red;
        }
    }
    return pixels;
}

__attribute__((export_name("start"))) void start(void) {
    static const char status[] = "Hello from C!";
    set_status(status, sizeof(status) - 1);
}
