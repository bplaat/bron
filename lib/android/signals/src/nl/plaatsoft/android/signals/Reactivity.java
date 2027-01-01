/*
 * Copyright (c) 2027 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.android.signals;

import java.util.ArrayList;

import org.jspecify.annotations.Nullable;

/// The global state of the signals, which are only used on the main thread
final class Reactivity {
    private static final int MAX_FLUSH_ROUNDS = 100;

    static @Nullable Observer observer;
    static @Nullable Scope owner;
    static int computing;
    /// Goes up on every signal change, a computed without observers is still up to date while it stays the same
    static long version;
    private static int batchDepth;
    private static boolean flushing;
    private static final ArrayList<Effect> pending = new ArrayList<>();

    private Reactivity() {}

    static void schedule(Effect effect) {
        pending.add(effect);
    }

    static void batch(Runnable function) {
        batchDepth++;
        try {
            function.run();
        } finally {
            batchDepth--;
        }
        if (batchDepth == 0)
            flush();
    }

    /// Runs the pending effects, the effects they make pending run in the next round
    private static void flush() {
        if (flushing)
            return;
        flushing = true;
        try {
            for (var round = 0; !pending.isEmpty(); round++) {
                if (round == MAX_FLUSH_ROUNDS) {
                    pending.clear();
                    throw new IllegalStateException("Effects keep changing the signals they read");
                }
                var effects = new ArrayList<>(pending);
                pending.clear();
                for (var effect : effects)
                    effect.update();
            }
        } finally {
            flushing = false;
        }
    }
}
