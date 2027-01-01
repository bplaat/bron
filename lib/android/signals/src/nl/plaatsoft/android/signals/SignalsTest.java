/*
 * Copyright (c) 2027 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.android.signals;

import static nl.plaatsoft.android.signals.Signals.batch;
import static nl.plaatsoft.android.signals.Signals.computed;
import static nl.plaatsoft.android.signals.Signals.effect;
import static nl.plaatsoft.android.signals.Signals.onCleanup;
import static nl.plaatsoft.android.signals.Signals.signal;
import static nl.plaatsoft.android.signals.Signals.untracked;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertThrows;

import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.concurrent.atomic.AtomicReference;

import org.junit.Test;

public class SignalsTest {
    @Test
    public void effectRunsNowAndWhenASignalChanges() {
        var count = signal(1);
        var seen = new ArrayList<Integer>();
        effect(() -> seen.add(count.get()));
        count.set(2);
        count.set(2);
        count.set(3);
        assertEquals(List.of(1, 2, 3), seen);
    }

    @Test
    public void computedIsLazyAndCached() {
        var count = signal(1);
        var runs = new int[1];
        var doubled = computed(() -> {
            runs[0]++;
            return count.get() * 2;
        });
        assertEquals(0, runs[0]);
        assertEquals(2, (int)doubled.get());
        assertEquals(2, (int)doubled.get());
        assertEquals(1, runs[0]);
        count.set(5);
        assertEquals(1, runs[0]);
        assertEquals(10, (int)doubled.get());
        assertEquals(2, runs[0]);
    }

    @Test
    public void diamondRunsEffectOnceWithoutGlitches() {
        var first = signal("a");
        var upper = computed(() -> first.get().toUpperCase(Locale.ROOT));
        var twice = computed(() -> first.get() + first.get());
        var seen = new ArrayList<String>();
        effect(() -> seen.add(upper.get() + twice.get()));
        first.set("b");
        assertEquals(List.of("Aaa", "Bbb"), seen);
    }

    @Test
    public void unchangedComputedStopsPropagation() {
        var count = signal(1);
        var even = computed(() -> count.get() % 2 == 0);
        var runs = new int[1];
        effect(() -> {
            even.get();
            runs[0]++;
        });
        count.set(3);
        count.set(5);
        assertEquals(1, runs[0]);
        count.set(6);
        assertEquals(2, runs[0]);
    }

    @Test
    public void batchRunsEffectsOnceAfterwards() {
        var a = signal(1);
        var b = signal(2);
        var seen = new ArrayList<Integer>();
        effect(() -> seen.add(a.get() + b.get()));
        batch(() -> {
            a.set(10);
            b.set(20);
            batch(() -> a.set(100));
            assertEquals(List.of(3), seen);
        });
        assertEquals(List.of(3, 120), seen);
    }

    @Test
    public void effectTracksOnlyTheSignalsOfItsLastRun() {
        var useA = signal(true);
        var a = signal(1);
        var b = signal(2);
        var runs = new int[1];
        effect(() -> {
            runs[0]++;
            if (useA.get())
                a.get();
            else
                b.get();
        });
        useA.set(false);
        a.set(10);
        assertEquals(2, runs[0]);
        b.set(20);
        assertEquals(3, runs[0]);
    }

    @Test
    public void untrackedReadsAreNotDependencies() {
        var a = signal(1);
        var b = signal(2);
        var runs = new int[1];
        effect(() -> {
            runs[0]++;
            a.get();
            untracked(b);
            b.peek();
        });
        b.set(3);
        assertEquals(1, runs[0]);
    }

    @Test
    public void effectCanSetOtherSignals() {
        var count = signal(1);
        var doubled = signal(0);
        effect(() -> doubled.set(count.get() * 2));
        var seen = new ArrayList<Integer>();
        effect(() -> seen.add(doubled.get()));
        count.set(4);
        assertEquals(List.of(2, 8), seen);
    }

    @Test
    public void scopeDisposesItsEffectsAndCleanups() {
        var count = signal(1);
        var seen = new ArrayList<String>();
        var scope = new Scope();
        scope.run(() -> {
            effect(() -> seen.add("run " + count.get()));
            onCleanup(() -> seen.add("cleanup"));
        });
        scope.dispose();
        count.set(2);
        assertEquals(List.of("run 1", "cleanup"), seen);
        assertEquals(0, count.observers.size());
    }

    @Test
    public void effectDisposesWhatItMadeBeforeRunningAgain() {
        var outer = signal(1);
        var inner = signal(1);
        var seen = new ArrayList<String>();
        effect(() -> {
            var o = outer.get();
            onCleanup(() -> seen.add("cleanup " + o));
            effect(() -> seen.add(o + ":" + inner.get()));
        });
        outer.set(2);
        inner.set(2);
        assertEquals(List.of("1:1", "cleanup 1", "2:1", "2:2"), seen);
        assertEquals(1, inner.observers.size());
    }

    @Test
    public void disposedComputedReadsItsSourcesAgain() {
        var count = signal(1);
        var scope = new Scope();
        var doubled = new AtomicReference<Computed<Integer>>();
        scope.run(() -> doubled.set(computed(() -> count.get() * 2)));
        assertEquals(2, (int)doubled.get().get());
        scope.dispose();
        assertEquals(0, count.observers.size());
        count.set(3);
        assertEquals(6, (int)doubled.get().get());
        assertEquals(0, count.observers.size());
    }

    @Test
    public void computedReadsItsSourcesOnlyWhileObserved() {
        var count = signal(1);
        var doubled = computed(() -> count.get() * 2);
        assertEquals(2, (int)doubled.get());
        assertEquals(0, count.observers.size());
        var scope = new Scope();
        var seen = new ArrayList<Integer>();
        scope.run(() -> effect(() -> seen.add(doubled.get())));
        assertEquals(1, count.observers.size());
        count.set(2);
        scope.dispose();
        assertEquals(0, count.observers.size());
        count.set(3);
        assertEquals(6, (int)doubled.get());
        assertEquals(List.of(2, 4), seen);
    }

    @Test
    public void effectRunningAgainKeepsItsComputedsCached() {
        var other = signal(0);
        var count = signal(1);
        var runs = new int[1];
        var doubled = computed(() -> {
            runs[0]++;
            return count.get() * 2;
        });
        effect(() -> {
            other.get();
            doubled.get();
        });
        other.set(1);
        other.set(2);
        assertEquals(1, runs[0]);
        count.set(2);
        assertEquals(2, runs[0]);
    }

    @Test
    public void computedCantSetSignals() {
        var count = signal(1);
        var broken = computed(() -> {
            count.set(2);
            return 0;
        });
        assertThrows(IllegalStateException.class, broken::get);
    }

    @Test
    public void computedCantReadItself() {
        var self = new AtomicReference<Computed<Integer>>();
        self.set(computed(() -> self.get().get()));
        assertThrows(IllegalStateException.class, self.get()::get);
    }

    @Test
    public void effectThatKeepsChangingItsSignalThrows() {
        var count = signal(0);
        assertThrows(IllegalStateException.class, () -> effect(() -> count.set(count.get() + 1)));
    }

    @Test
    public void computedChainRecomputesOnlyWhatChanged() {
        var count = signal(1);
        var runs = new int[2];
        var sign = computed(() -> {
            runs[0]++;
            return count.get() >= 0;
        });
        var label = computed(() -> {
            runs[1]++;
            return sign.get() ? "positive" : "negative";
        });
        var seen = new ArrayList<String>();
        effect(() -> seen.add(label.get()));
        count.set(2);
        count.set(-1);
        assertEquals(List.of("positive", "negative"), seen);
        assertEquals(3, runs[0]);
        assertEquals(2, runs[1]);
    }

    @Test
    public void scopeCallReturnsAndOwnsWhatItMade() {
        var count = signal(1);
        var seen = new ArrayList<Integer>();
        var scope = new Scope();
        var effect = scope.call(() -> effect(() -> seen.add(count.get())));
        count.set(2);
        scope.dispose();
        count.set(3);
        assertEquals(List.of(1, 2), seen);
        effect.dispose();
    }

    @Test
    public void nestedScopeIsDisposedWithItsOwner() {
        var count = signal(1);
        var seen = new ArrayList<Integer>();
        var outer = new Scope();
        outer.run(() -> new Scope().run(() -> effect(() -> seen.add(count.get()))));
        outer.dispose();
        count.set(2);
        assertEquals(List.of(1), seen);
    }
}
