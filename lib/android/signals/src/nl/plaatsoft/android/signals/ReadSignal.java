/*
 * Copyright (c) 2027 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.android.signals;

import java.util.ArrayList;
import java.util.Objects;
import java.util.function.Supplier;

import org.jspecify.annotations.Nullable;

/// A value that computeds and effects track when they read it, a signal or a computed
public abstract class ReadSignal<T extends @Nullable Object> implements Supplier<T> {
    final ArrayList<Observer> observers = new ArrayList<>();

    ReadSignal() {}

    /// Reads the value, a computed or effect that reads it runs again when it changes
    @Override public abstract T get();

    /// Reads the value without tracking it
    public abstract T peek();

    /// Brings the value up to date before an observer compares it
    void refresh() {}

    final void track() {
        var observer = Reactivity.observer;
        if (observer != null)
            observer.addSource(this);
    }

    final void addObserver(Observer observer) {
        observers.add(observer);
    }

    final void removeObserver(Observer observer) {
        observers.remove(observer);
        if (observers.isEmpty())
            unobserved();
    }

    /// Called when the last observer stops reading this value
    void unobserved() {}

    final void notifyObservers(int state) {
        notifyObservers(state, null);
    }

    final void notifyObservers(int state, @Nullable Observer except) {
        for (var i = 0; i < observers.size(); i++) {
            var observer = observers.get(i);
            if (!Objects.equals(observer, except))
                observer.stale(state);
        }
    }
}
