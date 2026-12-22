package com.example.hello;

import org.jspecify.annotations.NullMarked;

@NullMarked
@SuppressWarnings("restricted")
final class Native {
    static {
        System.loadLibrary("hello");
        System.loadLibrary("rust-jni-lib");
    }

    private Native() {}

    /** Implemented in Rust */
    static native int add(int a, int b);

    /** Implemented in native.c */
    static native int multiply(int a, int b);
}
