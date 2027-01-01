/*
 * Copyright (c) 2027 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.android.signals;

import java.util.ArrayList;
import java.util.function.Supplier;

import org.jspecify.annotations.Nullable;

/// A computed or effect that depends on the signals it reads
abstract class Observer extends Scope {
    static final int CLEAN = 0;
    static final int CHECK = 1;
    static final int DIRTY = 2;

    private ArrayList<ReadSignal<?>> sources = new ArrayList<>();
    private @Nullable ArrayList<ReadSignal<?>> previousSources;
    int state = DIRTY;

    /// Marks this observer as maybe changed with CHECK or changed with DIRTY
    abstract void stale(int newState);

    final void addSource(ReadSignal<?> source) {
        if (sources.contains(source))
            return;
        sources.add(source);
        // A source of the last run is still observed, so it stays up to date
        var previous = previousSources;
        if (previous == null || !previous.contains(source))
            source.addObserver(this);
    }

    final void clearSources() {
        var old = sources;
        sources = new ArrayList<>();
        for (var source : old)
            source.removeObserver(this);
    }

    /// Brings the computed sources up to date, which marks this observer DIRTY when one of them changed
    final void refreshSources() {
        for (var i = 0; i < sources.size() && state == CHECK; i++)
            sources.get(i).refresh();
        if (state == CHECK)
            state = CLEAN;
    }

    /// Runs a function that tracks the signals it reads as sources of this observer
    /// Sources are released only after the run, so a computed that is read again keeps its value
    final <T> T track(Supplier<T> function) {
        var previous = sources;
        previousSources = previous;
        sources = new ArrayList<>();
        var previousObserver = Reactivity.observer;
        Reactivity.observer = this;
        try {
            return function.get();
        } finally {
            Reactivity.observer = previousObserver;
            previousSources = null;
            for (var source : previous) {
                if (!sources.contains(source))
                    source.removeObserver(this);
            }
        }
    }

    @Override
    public void dispose() {
        super.dispose();
        clearSources();
    }
}
