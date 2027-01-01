/*
 * Copyright (c) 2027 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.android.signals;

import java.util.function.Supplier;

import org.jspecify.annotations.Nullable;

/// Makes signals, computeds and effects, import its functions statically
public final class Signals {
    private Signals() {}

    /// A value that runs the effects that read it again when it changes
    public static <T extends @Nullable Object> Signal<T> signal(T value) {
        return new Signal<>(value);
    }

    /// A value derived from other signals, computed again when one of them changes and it is read
    public static <T extends @Nullable Object> Computed<T> computed(Supplier<T> function) {
        return new Computed<>(function);
    }

    /// Runs a function now and again after the signals it read changed, until it or its owner is disposed
    public static Effect effect(Runnable function) {
        return new Effect(function);
    }

    /// Runs a function that sets signals, the effects that depend on them run once after it
    public static void batch(Runnable function) {
        Reactivity.batch(function);
    }

    /// Runs a function without tracking the signals it reads
    public static <T extends @Nullable Object> T untracked(Supplier<T> function) {
        var previous = Reactivity.observer;
        Reactivity.observer = null;
        try {
            return function.get();
        } finally {
            Reactivity.observer = previous;
        }
    }

    /// Runs a function when the current effect runs again or the current scope is disposed
    public static void onCleanup(Runnable cleanup) {
        var owner = Reactivity.owner;
        if (owner == null)
            throw new IllegalStateException("onCleanup needs an effect or scope");
        owner.onDispose(cleanup);
    }
}
