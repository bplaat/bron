/*
 * Copyright (c) 2027 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.android.signals;

import java.util.Objects;
import java.util.function.Supplier;

import org.jspecify.annotations.Nullable;

/// A value derived from other signals, computed when it is read after one of them changed. It notifies its own
/// observers only when the new value is not equal to the old one. It reads its sources only while it has observers
/// itself, so it is garbage collected with its observers, even when it reads a signal that lives longer.
public final class Computed<T extends @Nullable Object> extends ReadSignal<T> {
    private final Supplier<T> function;
    private final Observer observer = new Observer() {
        @Override
        void stale(int newState) {
            if (state >= newState)
                return;
            var wasClean = state == CLEAN;
            state = newState;
            if (wasClean)
                notifyObservers(CHECK);
        }
    };
    private @Nullable T value;
    private long version = -1;
    private boolean computing = false;

    Computed(Supplier<T> function) {
        this.function = function;
    }

    @Override
    public T get() {
        // A disposed computed is not tracked, it reads its sources again every time
        if (!observer.disposed)
            track();
        return peek();
    }

    @Override
    @SuppressWarnings("NullAway")
    public T peek() {
        if (observer.disposed)
            return function.get();
        refresh();
        return value;
    }

    @Override
    void refresh() {
        if (computing)
            throw new IllegalStateException("A computed reads itself");
        // Without observers nothing tells it about changes, so it computes again after any signal changed
        var observed = !observers.isEmpty();
        if (observed && observer.state == Observer.CHECK)
            observer.refreshSources();
        if (observed ? observer.state != Observer.DIRTY : version == Reactivity.version)
            return;

        computing = true;
        Reactivity.computing++;
        T newValue;
        try {
            newValue = observed ? observer.track(function) : Signals.untracked(function);
        } finally {
            computing = false;
            Reactivity.computing--;
        }
        if (!observed) {
            value = newValue;
            version = Reactivity.version;
            return;
        }
        observer.state = Observer.CLEAN;
        if (!Objects.equals(value, newValue)) {
            value = newValue;
            // The observer that is reading it now gets the new value already
            notifyObservers(Observer.DIRTY, Reactivity.observer);
        }
    }

    @Override
    void unobserved() {
        observer.clearSources();
        observer.state = Observer.DIRTY;
        version = -1;
    }
}
