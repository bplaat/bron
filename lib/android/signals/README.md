# Signals

A small library for declarative UI with plain Android views in Java, with the same ideas as
[Preact Signals](https://preactjs.com/guide/v10/signals/). Views are made once, XML layouts keep working, and bindings
update only the views whose signals changed, without a virtual DOM.

```java
var tab = signal(0);
var onMap = computed(() -> tab.get() == TAB_MAP);

text(titleLabel, () -> titles[tab.get()]);
visible(globeButton, onMap);
bind(viewFlipper, ViewFlipper::setDisplayedChild, tab);
effect(() -> backCallback.setEnabled(tab.get() != TAB_MAP));

tab.set(TAB_PLACES); // The title, button, flipper and back callback follow
```

- `signal` holds a value, `set` runs the effects that read it when the new value is not equal to the old one
- `computed` derives a value from other signals, it is computed when it is read after one of them changed and only
  notifies its readers when its value changed, it only depends on its signals while something reads it, so a
  computed in a field is freed with the activity
- `effect` runs a function now and again after the signals it read changed, `batch` runs the effects once after
  setting more signals and `untracked` or `peek` reads without depending on a signal
- `bind`, `text` and `visible` call a setter of a view now and when its value changes, they skip equal values
- `input` binds a text field both ways, typing sets the signal and setting the signal changes the text
- `ItemAdapter` is a recycler view adapter that renders a row once with bindings of a signal of its item, a new list is
  compared on a background thread, so only changed rows update, in place without a fade

```java
var adapter = new ItemAdapter<Trip>(Trip::id, (parent, trip) -> {
    var view = LayoutInflater.from(this).inflate(R.layout.item_trip, parent, false);
    text(view.findViewById(R.id.trip_name), () -> trip.get().name());
    view.setOnClickListener(v -> openTrip(trip.peek()));
    return view;
});
adapter.submit(trips);
```

A bigger adapter is a subclass that overrides `render`, and `viewType` for more kinds of rows:

```java
public class TripsAdapter extends ItemAdapter<Trip> {
    public TripsAdapter() {
        super(Trip::id);
    }

    @Override
    protected View render(ViewGroup parent, ReadSignal<Trip> trip) {
        var view = LayoutInflater.from(parent.getContext()).inflate(R.layout.item_trip, parent, false);
        text(view.findViewById(R.id.trip_name), () -> trip.get().name());
        return view;
    }
}
```

Signals are only used on the main thread, set them after a background task is done. Submit a new list instance, the
items are compared with `equals`, a subclass can override `areContentsTheSame`. The new list of an adapter is shown a
moment later, so a row can read other signals before its new item arrives.

## Stores

A store that lives longer than an activity, like a singleton with the saved data, has a version signal instead of
listeners. It sets the signal after every change and readers read it in an effect or computed to run again then:

```java
private final Signal<Integer> version = signal(0);

public int version() {
    return version.get();
}

private void notifyChanged() {
    version.set(version.peek() + 1);
}
```

## Lifetime

Effects stop when nothing references them anymore, together with the activity when they only read signals of the
activity. An effect that reads a signal that lives longer, like one of a singleton, keeps the activity alive, so make
it in a `Scope` and dispose that in `onDestroy`:

```java
private final Scope scope = new Scope();

scope.run(() -> text(countLabel, () -> {
    places.version();
    return String.valueOf(places.count());
}));

@Override
protected void onDestroy() {
    super.onDestroy();
    scope.dispose();
}
```

The effects, computeds and scopes made in a scope, effect or adapter are disposed with it, an effect disposes them
and its `onCleanup` functions before it runs again.
