package com.example.calculator;

import org.jspecify.annotations.NullMarked;

@NullMarked
@SuppressWarnings("restricted")
public final class Calculator {
    static {
        System.loadLibrary("calculator");
    }

    private Calculator() {}

    /** Implemented in calculator.c */
    public static native int subtract(int a, int b);
}
