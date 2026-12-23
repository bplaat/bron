# Maps

A small interactive map widget for my Android apps that draws [OpenStreetMap](https://www.openstreetmap.org/) tiles on a plain canvas. It doesn't need Google Play Services or an API key.

```xml
<nl.plaatsoft.android.maps.MapView android:id="@+id/map"
    android:layout_width="match_parent"
    android:layout_height="280dp" />
```

```java
MapView mapView = findViewById(R.id.map);
mapView.setMarkers(List.of(new Marker(new LatLng(52.09, 5.12), "Utrecht", Color.RED)));
mapView.fitMarkers();
mapView.setOnMarkerClickListener(index -> {});
mapView.setOnMapClickListener(position -> {});
```

- Drag, fling, pinch and double tap to move and zoom
- Markers with a label, labels that would cover each other are hidden until you zoom in
- Follows the dark theme by inverting the colors of the tiles
- Tiles are loaded with the `fetch` library and downloaded again after a week, but old ones are still used when there is no internet. Its cache deletes the least recently used files above 64 MB.
- A scale bar and the attribution that the tile server requires
- `setTileSource` uses another tile server, for OpenStreetMap give your app its own user agent, because the [tile usage policy](https://operations.osmfoundation.org/policies/tiles/) wants to know which app it is
