/*
 * Copyright (c) 2027 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.android.signals;

/// Runs a function now and again after the signals it read changed. The effects, computeds and scopes made in the
/// function and its `onCleanup` functions are disposed before it runs again.
public final class Effect extends Observer {
    private final Runnable function;

    Effect(Runnable function) {
        this.function = function;
        execute();
    }

    @Override
    void stale(int newState) {
        if (state == CLEAN)
            Reactivity.schedule(this);
        if (state < newState)
            state = newState;
    }

    void update() {
        if (disposed)
            return;
        if (state == CHECK)
            refreshSources();
        if (state == DIRTY)
            execute();
    }

    // The effects that the function makes pending run after it
    private void execute() {
        // Clean first, so a signal that changes while the function runs schedules it again
        state = CLEAN;
        cleanup();
        Reactivity.batch(() -> call(() -> track(() -> {
            function.run();
            return null;
        })));
    }
}
