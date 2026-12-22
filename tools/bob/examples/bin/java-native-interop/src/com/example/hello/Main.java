package com.example.hello;

import org.jspecify.annotations.NullMarked;

@NullMarked
public final class Main {
    private Main() {}

    public static void main(String[] args) {
        System.out.println("Hello add " + Native.add(3, 4) + " from Rust!");
        System.out.println("Hello multiply " + Native.multiply(3, 4) + " from C!");
    }
}
