package com.example.device;

import org.jspecify.annotations.NullMarked;

@NullMarked
@SuppressWarnings("restricted")
public final class Device {
    static {
        System.loadLibrary("device");
    }

    private Device() {}

    /** Implemented in device.c */
    public static native int apiLevel();
}
