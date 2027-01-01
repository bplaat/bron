/*
 * Copyright (c) 2027 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.android.signals;

import java.util.Objects;
import java.util.function.BiConsumer;
import java.util.function.Supplier;

import android.text.Editable;
import android.text.TextWatcher;
import android.view.View;
import android.widget.TextView;

import org.jspecify.annotations.Nullable;

/// Keeps views up to date with signals, import its functions statically
public final class Bindings {
    private Bindings() {}

    /// Calls a setter with the value now and again when it changes to a different value, like
    /// `bind(title, TextView::setText, () -> titles[tab.get()])`
    public static <V, T extends @Nullable Object> Effect bind(V target, BiConsumer<V, T> setter, Supplier<T> value) {
        return Signals.effect(new Binding<>(target, setter, value));
    }

    /// Sets the text of the view
    public static Effect text(TextView view, Supplier<? extends @Nullable CharSequence> text) {
        return bind(view, TextView::setText, text);
    }

    /// Keeps the text of an input and a signal the same, in both directions
    public static Effect input(TextView view, Signal<String> text) {
        view.addTextChangedListener(new TextWatcher() {
            @Override
            public void beforeTextChanged(CharSequence value, int start, int count, int after) {}

            @Override
            public void onTextChanged(CharSequence value, int start, int before, int count) {}

            @Override
            public void afterTextChanged(Editable value) {
                text.set(value.toString());
            }
        });
        // Only set a different text, which would move the cursor to the start
        return bind(view, (target, value) -> {
            if (!value.contentEquals(target.getText()))
                target.setText(value);
        }, text);
    }

    /// Shows the view when the value is true and hides it when it is false
    public static Effect visible(View view, Supplier<Boolean> shown) {
        return bind(view, (target, value) -> target.setVisibility(value ? View.VISIBLE : View.GONE), shown);
    }

    private static final class Binding<V, T extends @Nullable Object> implements Runnable {
        private final V target;
        private final BiConsumer<V, T> setter;
        private final Supplier<T> value;
        private boolean applied = false;
        private @Nullable T last;

        Binding(V target, BiConsumer<V, T> setter, Supplier<T> value) {
            this.target = target;
            this.setter = setter;
            this.value = value;
        }

        @Override
        public void run() {
            var next = value.get();
            if (applied && Objects.equals(last, next))
                return;
            applied = true;
            last = next;
            // A setter can call listeners that read signals, those are not dependencies of the binding
            Signals.untracked(() -> {
                setter.accept(target, next);
                return null;
            });
        }
    }
}
