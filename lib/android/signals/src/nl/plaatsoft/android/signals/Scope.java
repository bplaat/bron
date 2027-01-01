/*
 * Copyright (c) 2027 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.android.signals;

import java.util.ArrayList;
import java.util.function.Supplier;

import org.jspecify.annotations.Nullable;

/// Owns the effects, computeds and scopes made in its `run`, which are disposed together with it. A scope made in
/// another scope or effect is disposed with that one.
public class Scope {
    private final ArrayList<Runnable> cleanups = new ArrayList<>();
    boolean disposed = false;

    public Scope() {
        var owner = Reactivity.owner;
        if (owner != null)
            owner.onDispose(this::dispose);
    }

    /// Runs a function with this scope as the owner of the effects, computeds and scopes it makes
    public final void run(Runnable function) {
        call(() -> {
            function.run();
            return null;
        });
    }

    /// Returns the result of a function with this scope as the owner of the effects, computeds and scopes it makes
    public final <T extends @Nullable Object> T call(Supplier<T> function) {
        var previous = Reactivity.owner;
        Reactivity.owner = this;
        try {
            return function.get();
        } finally {
            Reactivity.owner = previous;
        }
    }

    /// Runs a function when this scope is disposed, or directly when it already is
    public final void onDispose(Runnable cleanup) {
        if (disposed)
            cleanup.run();
        else
            cleanups.add(cleanup);
    }

    /// Runs the cleanups in the reverse order than they were added
    final void cleanup() {
        var functions = new ArrayList<>(cleanups);
        cleanups.clear();
        for (var i = functions.size() - 1; i >= 0; i--)
            functions.get(i).run();
    }

    /// Disposes the effects, computeds and scopes this scope owns
    public void dispose() {
        if (disposed)
            return;
        disposed = true;
        cleanup();
    }
}
