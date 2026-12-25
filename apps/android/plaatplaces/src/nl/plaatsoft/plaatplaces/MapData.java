/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.plaatplaces;

import java.io.BufferedReader;
import java.io.IOException;
import java.io.InputStreamReader;
import java.nio.charset.StandardCharsets;
import java.text.Collator;
import java.text.Normalizer;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.HashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.function.Consumer;

import android.content.Context;
import android.graphics.Path;
import android.graphics.RectF;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;

import org.jspecify.annotations.Nullable;

/// The countries, regions, cities and airports from the assets made by the generator in `tools`. Borders are SVG
/// path data in lon / lat units of 0.01 degree, the map shows them in the Miller projection
public class MapData {
    public static final List<String> CONTINENTS = List.of("AF", "AS", "EU", "NA", "SA", "OC", "AN");
    public static final RectF WORLD = new RectF(-18000, -13200, 18000, 13200);

    private static final ExecutorService executor = Executors.newSingleThreadExecutor();
    private static final Handler handler = new Handler(Looper.getMainLooper());
    private static final List<Consumer<MapData>> waiting = new ArrayList<>();
    private static @Nullable MapData instance;

    public final List<Country> countries = new ArrayList<>();
    public final List<Region> regions = new ArrayList<>();
    public final List<City> cities = new ArrayList<>();
    public final List<Airport> airports = new ArrayList<>();
    private final Map<String, Country> countryByCode = new HashMap<>();
    private final Map<String, Region> regionByCode = new HashMap<>();
    private final Map<String, City> cityByCode = new HashMap<>();
    private final Map<String, Airport> airportByCode = new HashMap<>();
    private final Map<String, List<Region>> regionsByCountry = new HashMap<>();
    private final Map<String, List<City>> citiesByCountry = new HashMap<>();
    private final Map<String, List<Airport>> airportsByCountry = new HashMap<>();
    private final Map<String, Shape> borders = new HashMap<>();

    /// Calls back on the main thread when the data is loaded, right away when it already is
    public static void load(Context context, Consumer<MapData> callback) {
        var data = instance;
        if (data != null) {
            callback.accept(data);
            return;
        }
        waiting.add(callback);
        if (waiting.size() > 1)
            return;
        var appContext = context.getApplicationContext();
        executor.execute(() -> {
            var loaded = new MapData(appContext);
            handler.post(() -> {
                instance = loaded;
                for (var waiter : waiting)
                    waiter.accept(loaded);
                waiting.clear();
            });
        });
    }

    private MapData(Context context) {
        for (var columns : readTsv(context, "countries.tsv")) {
            var label = columns[5].split(",", -1);
            var focus = columns[6].split(",", -1);
            var country = new Country(columns[0], columns[1], columns[2], columns[3].equals("1"),
                Long.parseLong(columns[4]), Float.parseFloat(label[0]), millerY(Float.parseFloat(label[1])),
                new RectF(Float.parseFloat(focus[0]), millerY(Float.parseFloat(focus[1])), Float.parseFloat(focus[2]),
                    millerY(Float.parseFloat(focus[3]))),
                columns[8], columns[9],
                Shape.parse(columns.length > 10 ? columns[10] : "", true, Integer.parseInt(columns[7])));
            countries.add(country);
            countryByCode.put(country.code(), country);
        }
        for (var columns : readTsv(context, "regions.tsv")) {
            var label = columns[3].split(",", -1);
            var region = new Region(columns[0], columns[1], Long.parseLong(columns[2]), Float.parseFloat(label[0]),
                millerY(Float.parseFloat(label[1])), columns[4], columns[5], Shape.parse(columns[6], true));
            regions.add(region);
            regionByCode.put(region.code(), region);
            group(regionsByCountry, region.country(), region);
        }
        for (var columns : readTsv(context, "borders.tsv"))
            borders.put(columns[0], Shape.parse(columns[1], false));
        for (var columns : readTsv(context, "cities.tsv")) {
            var lon = Float.parseFloat(columns[1]);
            var lat = Float.parseFloat(columns[2]);
            var city = new City(columns[0] + ":" + columns[4], columns[0], lon, lat, millerY(lat),
                Long.parseLong(columns[3]), columns[4]);
            if (cityByCode.containsKey(city.code()))
                continue;
            cities.add(city);
            cityByCode.put(city.code(), city);
            group(citiesByCountry, city.country(), city);
        }
        for (var columns : readTsv(context, "airports.tsv")) {
            var lon = Float.parseFloat(columns[2]);
            var lat = Float.parseFloat(columns[3]);
            var airport = new Airport(columns[0], columns[1], lon, lat, millerY(lat), columns[4]);
            airports.add(airport);
            airportByCode.put(airport.code(), airport);
            group(airportsByCountry, airport.country(), airport);
        }
    }

    private static <T> void group(Map<String, List<T>> groups, String key, T item) {
        var list = groups.get(key);
        if (list == null) {
            list = new ArrayList<>();
            groups.put(key, list);
        }
        list.add(item);
    }

    /// The assets are generated, so a build can miss them and then there are no rows
    private static List<String[]> readTsv(Context context, String name) {
        var rows = new ArrayList<String[]>();
        try (var reader =
                 new BufferedReader(new InputStreamReader(context.getAssets().open(name), StandardCharsets.UTF_8))) {
            String line;
            while ((line = reader.readLine()) != null)
                rows.add(line.split("\t", -1));
        } catch (IOException exception) {
            Log.e(context.getPackageName(), "Can't read map data: " + name, exception);
        }
        return rows;
    }

    // MARK: Lookups
    public @Nullable Country getCountry(String code) {
        return countryByCode.get(code);
    }

    public @Nullable Region getRegion(String code) {
        return regionByCode.get(code);
    }

    public @Nullable City getCity(String code) {
        return cityByCode.get(code);
    }

    public @Nullable Airport getAirport(String code) {
        return airportByCode.get(code);
    }

    public @Nullable Shape getBorders(String country) {
        return borders.get(country);
    }

    public List<Region> getRegions(String country) {
        var list = regionsByCountry.get(country);
        return list != null ? list : Collections.emptyList();
    }

    public List<City> getCities(String country) {
        var list = citiesByCountry.get(country);
        return list != null ? list : Collections.emptyList();
    }

    public List<Airport> getAirports(String country) {
        var list = airportsByCountry.get(country);
        return list != null ? list : Collections.emptyList();
    }

    /// The countries whose name contains the query, sorted by name
    public List<Country> searchCountries(Context context, String query) {
        var search = normalize(query);
        var found = new ArrayList<Country>();
        for (var country : countries) {
            if (normalize(country.name(context)).contains(search) || normalize(country.nameEn()).contains(search))
                found.add(country);
        }
        var collator = Collator.getInstance();
        found.sort((a, b) -> collator.compare(a.name(context), b.name(context)));
        return found;
    }

    /// Lower case without accents, so "aland" finds Åland
    private static String normalize(String text) {
        return Normalizer.normalize(text, Normalizer.Form.NFD).replaceAll("\\p{M}", "").toLowerCase(Locale.ROOT);
    }

    /// The country of a point on the map, small countries are found by their label when the point is near
    public @Nullable Country findCountry(float x, float y, float nearDistance) {
        Country nearest = null;
        var nearestDistance = nearDistance;
        for (var country : countries) {
            if (country.shape().contains(x, y))
                return country;
            var distance = (float)Math.hypot(country.labelX() - x, country.labelY() - y);
            if (country.shape().bounds.width() < nearDistance && distance < nearestDistance) {
                nearest = country;
                nearestDistance = distance;
            }
        }
        return nearest;
    }

    public @Nullable Region findRegion(float x, float y, @Nullable String country) {
        for (var region : country != null ? getRegions(country) : regions) {
            if (region.shape().contains(x, y))
                return region;
        }
        return null;
    }

    // MARK: Projection
    /// The Miller cylindrical projection of a latitude in map units, so the far north and south look less big
    public static float millerY(float y) {
        var lat = Math.toRadians(Math.max(-8900, Math.min(8900, -y)) / 100.0);
        return (float)(-Math.toDegrees(1.25 * Math.log(Math.tan(Math.PI / 4 + 0.4 * lat))) * 100);
    }

    /// The inverse of millerY, from the projected map units back to plain map units
    public static float plainY(float millerY) {
        var t = -Math.toRadians(millerY / 100) / 1.25;
        return (float)(-Math.toDegrees((Math.atan(Math.exp(t)) - Math.PI / 4) / 0.4) * 100);
    }

    public static boolean isDutch(Context context) {
        return context.getResources().getConfiguration().getLocales().get(0).getLanguage().equals("nl");
    }

    // MARK: Models
    public static record Country(String code, String iso2, String continent, boolean sovereign, long area, float labelX,
        float labelY, RectF focus, String nameEn, String nameNl, Shape shape) {
        public String name(Context context) {
            return isDutch(context) ? nameNl : nameEn;
        }

        /// The flag emoji made from the two regional indicator letters of the ISO code
        public String flag() {
            if (iso2.length() != 2)
                return "\uD83C\uDFF3";
            return new String(Character.toChars(0x1F1E6 + iso2.charAt(0) - 'A'))
                + new String(Character.toChars(0x1F1E6 + iso2.charAt(1) - 'A'));
        }
    }

    public static record Region(
        String code, String country, long area, float labelX, float labelY, String nameEn, String nameNl, Shape shape) {
        public String name(Context context) {
            return isDutch(context) ? nameNl : nameEn;
        }
    }

    public static record City(
        String code, String country, float lon, float lat, float y, long population, String name) {}

    public static record Airport(String code, String country, float lon, float lat, float y, String name) {}

    // MARK: Shape
    /// The rings of a border, both in lon / lat units for the globe and projected for the map
    public static class Shape {
        public final float[] points;
        public final float[] projected;
        public final int[] ringEnds;
        public final boolean closed;
        // The rings on a land border, the ocean islands come after them
        public final int landRings;
        public final RectF bounds = new RectF();
        private @Nullable Path path;

        private Shape(float[] points, int[] ringEnds, boolean closed, int landRings) {
            this.points = points;
            this.ringEnds = ringEnds;
            this.closed = closed;
            this.landRings = landRings;
            projected = new float[points.length];
            for (var i = 0; i < points.length; i += 2) {
                projected[i] = points[i];
                projected[i + 1] = millerY(points[i + 1]);
            }
            if (projected.length > 0) {
                bounds.set(projected[0], projected[1], projected[0], projected[1]);
                for (var i = 2; i < projected.length; i += 2)
                    bounds.union(projected[i], projected[i + 1]);
            }
        }

        /// Parses the `M x y l dx dy ... z` path data of the generator, numbers are separated by a space or by
        /// their minus sign
        public static Shape parse(String data, boolean closed) {
            return parse(data, closed, Integer.MAX_VALUE);
        }

        /// Parses the path data of a country with the number of rings on a land border
        public static Shape parse(String data, boolean closed, int landRings) {
            var points = new float[64];
            var count = 0;
            var ringEnds = new ArrayList<Integer>();
            var command = 'M';
            var numbers = new int[2];
            var numberCount = 0;
            float x = 0;
            float y = 0;
            var index = 0;
            var length = data.length();
            while (index < length) {
                var c = data.charAt(index);
                if (c == 'M' || c == 'l') {
                    if (c == 'M' && count > 0 && (ringEnds.isEmpty() || ringEnds.get(ringEnds.size() - 1) != count))
                        ringEnds.add(count);
                    command = c;
                    index++;
                } else if (c == 'z') {
                    ringEnds.add(count);
                    index++;
                } else if (c == ' ') {
                    index++;
                } else {
                    var negative = c == '-';
                    if (negative)
                        index++;
                    var value = 0;
                    while (index < length && Character.isDigit(data.charAt(index)))
                        value = value * 10 + data.charAt(index++) - '0';
                    numbers[numberCount++] = negative ? -value : value;
                    if (numberCount == 2) {
                        numberCount = 0;
                        if (command == 'M') {
                            x = numbers[0];
                            y = numbers[1];
                        } else {
                            x += numbers[0];
                            y += numbers[1];
                        }
                        if (count + 2 > points.length)
                            points = Arrays.copyOf(points, points.length * 2);
                        points[count++] = x;
                        points[count++] = y;
                    }
                }
            }
            if (count > 0 && (ringEnds.isEmpty() || ringEnds.get(ringEnds.size() - 1) != count))
                ringEnds.add(count);
            var ends = new int[ringEnds.size()];
            for (var i = 0; i < ends.length; i++)
                ends[i] = ringEnds.get(i);
            return new Shape(Arrays.copyOf(points, count), ends, closed, landRings);
        }

        /// The projected path, made once and kept
        public Path path() {
            var cached = path;
            if (cached != null)
                return cached;
            var newPath = path(0);
            path = newPath;
            return newPath;
        }

        /// The projected path without the ocean islands smaller than the size, for small overview maps
        public Path path(float minSize) {
            var newPath = new Path();
            newPath.setFillType(Path.FillType.EVEN_ODD);
            var start = 0;
            for (var ring = 0; ring < ringEnds.length; ring++) {
                var end = ringEnds[ring];
                float minX = projected[start], maxX = minX, minY = projected[start + 1], maxY = minY;
                for (var i = start + 2; i < end; i += 2) {
                    minX = Math.min(minX, projected[i]);
                    maxX = Math.max(maxX, projected[i]);
                    minY = Math.min(minY, projected[i + 1]);
                    maxY = Math.max(maxY, projected[i + 1]);
                }
                if (ring < landRings || Math.max(maxX - minX, maxY - minY) >= minSize) {
                    newPath.moveTo(projected[start], projected[start + 1]);
                    for (var i = start + 2; i < end; i += 2)
                        newPath.lineTo(projected[i], projected[i + 1]);
                    if (closed)
                        newPath.close();
                }
                start = end;
            }
            return newPath;
        }

        /// Whether the projected point is inside the rings, with the even-odd rule like the path
        public boolean contains(float x, float y) {
            return closed && bounds.contains(x, y) && contains(projected, x, y);
        }

        /// Whether the lon / lat point is inside the rings
        public boolean containsLonLat(float lon, float lat) {
            return closed && contains(points, lon, lat);
        }

        private boolean contains(float[] coordinates, float x, float y) {
            var inside = false;
            var start = 0;
            for (var end : ringEnds) {
                for (int i = start, j = end - 2; i < end; j = i, i += 2) {
                    var ay = coordinates[i + 1];
                    var by = coordinates[j + 1];
                    if ((ay > y) != (by > y)
                        && x < (coordinates[j] - coordinates[i]) * (y - ay) / (by - ay) + coordinates[i])
                        inside = !inside;
                }
                start = end;
            }
            return inside;
        }
    }
}
