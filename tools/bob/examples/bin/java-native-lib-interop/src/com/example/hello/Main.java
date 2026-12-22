package com.example.hello;

import com.example.calculator.Calculator;

public final class Main {
    private Main() {}

    public static void main(String[] args) {
        System.out.println("Hello subtract " + Calculator.subtract(7, 4) + " from C in a library!");
    }
}
