package com.example.calculator;

import static org.junit.Assert.assertEquals;

import org.jspecify.annotations.NullMarked;
import org.junit.Test;

@NullMarked
public class CalculatorTest {
    @Test
    public void testSubtract() {
        assertEquals(3, Calculator.subtract(7, 4));
    }
}
