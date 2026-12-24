# Material

A small [Material 3](https://m3.material.io/) theme, styles and components library for my Android apps, because I just want to use plain Android views. The names are the same as in the [Material Components](https://github.com/material-components/material-components-android) library of Google, and R8 removes everything that an app doesn't use.

## Theme

Extend `Theme.Material3.DayNight.NoActionBar` and set the color roles:

```xml
<style name="Theme.App" parent="Theme.Material3.DayNight.NoActionBar">
    <item name="colorPrimary">@color/accent_color</item>
    <item name="colorSurface">@color/background_color</item>
    <item name="colorOnSurface">@color/primary_text_color</item>
</style>
```

The roles have no default colors, a view that uses a missing role crashes when it is inflated. See [attrs.xml](res/values/attrs.xml) for all roles.

## Components

- `AppBarLayout` extends behind the status bar and changes color while the content next to it is scrolled, with style `Widget.Material3.AppBarLayout.Vertical` it holds a `Widget.Material3.Toolbar` row with more rows such as chips under it
- `BottomNavigationView` shows the items of an `app:menu` resource
- `MaxWidthLinearLayout` keeps its content readable on large screens by limiting its width
- `Snackbar` shows a short message with an optional action, above the view of `setAnchorView`
- `TabLayout` shows its `Widget.Material3.TabLayout.Tab` children as tabs, with an indicator that follows the `setScrollPosition` of a pager
- `TextInputLayout` floats its `android:hint` as label above an `EditText`, or above a read only `TextView` as exposed dropdown menu
- `EdgeToEdgeUtils` keeps the content clear of the system bars, display cutout and keyboard

The other components are styles for platform views, such as `Widget.Material3.Button.TonalButton`, `Widget.Material3.ListItem.Button`, `Widget.Material3.TextInputLayout.OutlinedBox`, `Widget.Material3.Chip.Filter` in a `Widget.Material3.ChipGroup`, `Widget.Material3.FloatingActionButton.Primary`, `Widget.Material3.LinearProgressIndicator` and `Widget.Material3.CardView.Filled`, see [styles.xml](res/values/styles.xml).
