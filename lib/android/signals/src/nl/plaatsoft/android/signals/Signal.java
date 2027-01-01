/*
 * Copyright (c) 2027 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.android.signals;

import java.util.Objects;

/// A value that notifies the computeds and effects that read it when it is set to a different value
public final class Signal<T extends @org.jspecify.annotations.Nullable Object> extends ReadSignal<T> {
    private T value;

    Signal(T value) {
        this.value = value;
    }

    @Override
    public T get() {
        track();
        return value;
    }

    @Override
    public T peek() {
        return value;
    }

    /// Sets the value and runs the effects that depend on it, when it is not equal to the old value
    public void set(T value) {
        if (Reactivity.computing > 0)
            throw new IllegalStateException("A computed can't set a signal");
        if (Objects.equals(this.value, value))
            return;
        this.value = value;
        Reactivity.version++;
        Reactivity.batch(() -> notifyObservers(Observer.DIRTY));
    }
}
