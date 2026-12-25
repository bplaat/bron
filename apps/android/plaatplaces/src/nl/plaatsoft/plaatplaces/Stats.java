/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.plaatplaces;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;

import nl.plaatsoft.plaatplaces.models.Place;
import nl.plaatsoft.plaatplaces.models.Trip;

import org.jspecify.annotations.Nullable;

/// The numbers of the passport, countries count the sovereign countries and territories count the rest
public record Stats(int countries, int countriesTotal, int territories, int territoriesTotal, int lived, int wishlist,
    double worldPercent, int continents, List<Continent> continentCounts, int regions, int cities, int airports,
    int trips, long days, @Nullable Trip longestTrip, List<String> topCountries) {
    /// The visited and total sovereign countries of a continent
    public record Continent(int visited, int total) {}

    public static Stats compute(MapData data, Places places, List<Trip> trips) {
        var countries = 0;
        var countriesTotal = 0;
        var territories = 0;
        var territoriesTotal = 0;
        var lived = 0;
        var wishlist = 0;
        long area = 0;
        long areaTotal = 0;
        var continentVisited = new int[MapData.CONTINENTS.size()];
        var continentTotal = new int[MapData.CONTINENTS.size()];
        var territoryVisited = new boolean[MapData.CONTINENTS.size()];
        for (var country : data.countries) {
            var status = places.getStatus(Place.TYPE_COUNTRY, country.code());
            var visited = status == Place.STATUS_VISITED || status == Place.STATUS_LIVED;
            var continent = continentIndex(country.continent());
            areaTotal += country.area();
            if (country.sovereign()) {
                countriesTotal++;
                continentTotal[continent]++;
            } else {
                territoriesTotal++;
            }
            if (status == Place.STATUS_LIVED)
                lived++;
            if (status == Place.STATUS_WISHLIST)
                wishlist++;
            if (!visited)
                continue;
            area += country.area();
            if (country.sovereign()) {
                countries++;
                continentVisited[continent]++;
            } else {
                territories++;
                territoryVisited[continent] = true;
            }
        }
        // A visited territory counts for a continent without countries, so Antarctica can be visited
        for (var i = 0; i < continentVisited.length; i++) {
            if (continentTotal[i] == 0 && territoryVisited[i])
                continentVisited[i] = 1;
        }
        var continents = 0;
        var continentCounts = new ArrayList<Continent>();
        for (var i = 0; i < continentVisited.length; i++) {
            if (continentVisited[i] > 0)
                continents++;
            continentCounts.add(new Continent(continentVisited[i], continentTotal[i]));
        }

        long days = 0;
        Trip longestTrip = null;
        var tripCounts = new HashMap<String, Integer>();
        for (var trip : trips) {
            days += trip.days();
            if (longestTrip == null || trip.days() > longestTrip.days())
                longestTrip = trip;
            for (var country : trip.countries())
                tripCounts.merge(country, 1, Integer::sum);
        }
        var topCountries = new ArrayList<>(tripCounts.keySet());
        topCountries.sort((a, b) -> {
            var countA = tripCounts.get(a);
            var countB = tripCounts.get(b);
            return Integer.compare(countB != null ? countB : 0, countA != null ? countA : 0);
        });

        return new Stats(countries, countriesTotal, territories, territoriesTotal, lived, wishlist,
            areaTotal > 0 ? area * 100.0 / areaTotal : 0, continents, continentCounts,
            countVisited(places, Place.TYPE_REGION), countVisited(places, Place.TYPE_CITY),
            countVisited(places, Place.TYPE_AIRPORT), trips.size(), days,
            longestTrip != null && longestTrip.days() > 0 ? longestTrip : null,
            topCountries.subList(0, Math.min(3, topCountries.size())));
    }

    public static int continentIndex(String continent) {
        var index = MapData.CONTINENTS.indexOf(continent);
        return index != -1 ? index : MapData.CONTINENTS.size() - 1;
    }

    public static int visitedRegions(MapData data, Places places, String country) {
        var count = 0;
        for (var region : data.getRegions(country)) {
            if (places.getStatus(Place.TYPE_REGION, region.code()) != Place.STATUS_NONE)
                count++;
        }
        return count;
    }

    private static int countVisited(Places places, int type) {
        var count = 0;
        for (var place : places.getPlaces(type)) {
            if (place.isVisited())
                count++;
        }
        return count;
    }
}
