/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.plaatplaces;

import static nl.plaatsoft.android.signals.Signals.signal;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.time.LocalDate;
import java.time.format.DateTimeParseException;
import java.util.ArrayList;
import java.util.Collection;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Objects;

import android.content.ContentValues;
import android.content.Context;
import android.database.Cursor;
import android.database.sqlite.SQLiteDatabase;
import android.database.sqlite.SQLiteOpenHelper;
import android.net.Uri;

import nl.plaatsoft.android.signals.Signal;
import nl.plaatsoft.plaatplaces.models.Place;
import nl.plaatsoft.plaatplaces.models.Profile;
import nl.plaatsoft.plaatplaces.models.Trip;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;
import org.jspecify.annotations.Nullable;

/// The places and trips of the profiles, the places of the selected profile are kept in memory for the map
public class Places {
    private static final String BACKUP_APP = "plaatplaces";
    private static final int BACKUP_VERSION = 1;

    private static @Nullable Places instance;

    private final Context context;
    private final Settings settings;
    private final SQLiteOpenHelper helper;
    private final Signal<Integer> version = signal(0);
    private List<Map<String, Place>> places = new ArrayList<>();
    private long profileId;

    public static Places get(Context context) {
        var places = instance;
        if (places == null) {
            places = new Places(context.getApplicationContext());
            instance = places;
        }
        return places;
    }

    private Places(Context context) {
        this.context = context;
        settings = new Settings(context);
        helper = new SQLiteOpenHelper(context, "places.db", null, 1) {
            @Override
            public void onCreate(SQLiteDatabase db) {
                db.execSQL("CREATE TABLE profiles (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL)");
                db.execSQL(
                    "CREATE TABLE places (profile_id INTEGER NOT NULL, type INTEGER NOT NULL, code TEXT NOT NULL, "
                    + "status INTEGER NOT NULL, year INTEGER, note TEXT, PRIMARY KEY (profile_id, type, code))");
                db.execSQL("CREATE TABLE trips (id INTEGER PRIMARY KEY AUTOINCREMENT, profile_id INTEGER NOT NULL, "
                    + "name TEXT NOT NULL, start_date TEXT, end_date TEXT, transport INTEGER NOT NULL, note TEXT)");
                db.execSQL("CREATE TABLE trip_countries (trip_id INTEGER NOT NULL, country TEXT NOT NULL, "
                    + "PRIMARY KEY (trip_id, country))");
                var values = new ContentValues();
                values.put("name", context.getString(R.string.profile_default_name));
                db.insert("profiles", null, values);
            }

            @Override
            public void onUpgrade(SQLiteDatabase db, int oldVersion, int newVersion) {}
        };
        selectProfile(settings.getProfileId());
    }

    // MARK: Changes
    /// Changes when the places change, read it in an effect or computed to rerun it then
    public int version() {
        return version.get();
    }

    private void notifyChanged() {
        version.set(version.peek() + 1);
        WidgetProvider.updateAllWidgets(context);
    }

    // MARK: Profiles
    public long getProfileId() {
        return profileId;
    }

    public List<Profile> getProfiles() {
        var profiles = new ArrayList<Profile>();
        try (var cursor = helper.getReadableDatabase().rawQuery("SELECT id, name FROM profiles ORDER BY id", null)) {
            while (cursor.moveToNext())
                profiles.add(new Profile(cursor.getLong(0), cursor.getString(1)));
        }
        return profiles;
    }

    public Profile getProfile() {
        for (var profile : getProfiles()) {
            if (profile.id() == profileId)
                return profile;
        }
        throw new IllegalStateException("The selected profile is missing");
    }

    public void setProfile(long id) {
        selectProfile(id);
        notifyChanged();
    }

    private void selectProfile(long id) {
        var profiles = getProfiles();
        profileId = profiles.get(0).id();
        for (var profile : profiles) {
            if (profile.id() == id)
                profileId = id;
        }
        settings.setProfileId(profileId);
        places = loadPlaces(profileId);
    }

    public long addProfile(String name) {
        var values = new ContentValues();
        values.put("name", name);
        return helper.getWritableDatabase().insert("profiles", null, values);
    }

    public void renameProfile(long id, String name) {
        var values = new ContentValues();
        values.put("name", name);
        helper.getWritableDatabase().update("profiles", values, "id = ?", new String[] {String.valueOf(id)});
        notifyChanged();
    }

    public void deleteProfile(long id) {
        var db = helper.getWritableDatabase();
        db.beginTransaction();
        try {
            clearProfile(db, id);
            db.delete("profiles", "id = ?", new String[] {String.valueOf(id)});
            db.setTransactionSuccessful();
        } finally {
            db.endTransaction();
        }
        setProfile(profileId == id ? 0 : profileId);
    }

    private static void clearProfile(SQLiteDatabase db, long id) {
        var args = new String[] {String.valueOf(id)};
        db.delete("places", "profile_id = ?", args);
        db.delete("trip_countries", "trip_id IN (SELECT id FROM trips WHERE profile_id = ?)", args);
        db.delete("trips", "profile_id = ?", args);
    }

    // MARK: Places
    /// The places of a profile, one map from code to place for each type
    public List<Map<String, Place>> loadPlaces(long id) {
        var loaded = emptyPlaces();
        try (var cursor = helper.getReadableDatabase().rawQuery(
                 "SELECT type, code, status, year, note FROM places WHERE profile_id = ?",
                 new String[] {String.valueOf(id)})) {
            while (cursor.moveToNext()) {
                var place = new Place(cursor.getInt(0), cursor.getString(1), cursor.getInt(2),
                    cursor.isNull(3) ? null : cursor.getInt(3), cursor.getString(4));
                if (place.type() >= 0 && place.type() < Place.TYPE_COUNT)
                    loaded.get(place.type()).put(place.code(), place);
            }
        }
        return loaded;
    }

    private static List<Map<String, Place>> emptyPlaces() {
        var places = new ArrayList<Map<String, Place>>();
        for (var type = 0; type < Place.TYPE_COUNT; type++)
            places.add(new HashMap<>());
        return places;
    }

    public Collection<Place> getPlaces(int type) {
        return places.get(type).values();
    }

    public @Nullable Place getPlace(int type, String code) {
        return places.get(type).get(code);
    }

    public int getStatus(int type, String code) {
        var place = getPlace(type, code);
        return place != null ? place.status() : Place.STATUS_NONE;
    }

    /// Sets the status of a place, a visited region, city or airport also marks its country as visited
    public void setStatus(int type, String code, int status, @Nullable String country) {
        saveStatus(type, code, status);
        if (country != null && type != Place.TYPE_COUNTRY && status != Place.STATUS_NONE
            && status != Place.STATUS_WISHLIST) {
            var countryStatus = getStatus(Place.TYPE_COUNTRY, country);
            if (countryStatus == Place.STATUS_NONE || countryStatus == Place.STATUS_WISHLIST)
                saveStatus(Place.TYPE_COUNTRY, country, Place.STATUS_VISITED);
        }
        notifyChanged();
    }

    private void saveStatus(int type, String code, int status) {
        var place = getPlace(type, code);
        save(new Place(type, code, status, place != null ? place.year() : null, place != null ? place.note() : null));
    }

    /// Sets the year of the first visit, a country with a year is visited
    public void setYear(String country, @Nullable Integer year) {
        var place = getPlace(Place.TYPE_COUNTRY, country);
        if (place == null && year == null)
            return;
        var status = place != null ? place.status() : Place.STATUS_NONE;
        if (year != null && (place == null || !place.isVisited()))
            status = Place.STATUS_VISITED;
        save(new Place(Place.TYPE_COUNTRY, country, status, year, place != null ? place.note() : null));
        notifyChanged();
    }

    public void setNote(int type, String code, String note) {
        var place = getPlace(type, code);
        var newNote = note.isEmpty() ? null : note;
        if (place == null ? newNote == null : Objects.equals(place.note(), newNote))
            return;
        save(new Place(type, code, place != null ? place.status() : Place.STATUS_NONE,
            place != null ? place.year() : null, newNote));
        notifyChanged();
    }

    private void save(Place place) {
        var db = helper.getWritableDatabase();
        if (place.status() == Place.STATUS_NONE && place.year() == null && place.note() == null) {
            db.delete("places", "profile_id = ? AND type = ? AND code = ?",
                new String[] {String.valueOf(profileId), String.valueOf(place.type()), place.code()});
            places.get(place.type()).remove(place.code());
            return;
        }
        insertPlace(db, profileId, place);
        places.get(place.type()).put(place.code(), place);
    }

    private static void insertPlace(SQLiteDatabase db, long profileId, Place place) {
        var values = new ContentValues();
        values.put("profile_id", profileId);
        values.put("type", place.type());
        values.put("code", place.code());
        values.put("status", place.status());
        values.put("year", place.year());
        values.put("note", place.note());
        db.insertWithOnConflict("places", null, values, SQLiteDatabase.CONFLICT_REPLACE);
    }

    // MARK: Trips
    public List<Trip> getTrips() {
        return loadTrips(helper.getReadableDatabase(), profileId);
    }

    private static List<Trip> loadTrips(SQLiteDatabase db, long profileId) {
        var trips = new ArrayList<Trip>();
        try (var cursor = db.rawQuery("SELECT id, name, start_date, end_date, transport, note FROM trips "
                     + "WHERE profile_id = ? ORDER BY start_date DESC, id DESC",
                 new String[] {String.valueOf(profileId)})) {
            while (cursor.moveToNext()) {
                var id = cursor.getLong(0);
                var countries = new ArrayList<String>();
                try (var countriesCursor = db.rawQuery(
                         "SELECT country FROM trip_countries WHERE trip_id = ?", new String[] {String.valueOf(id)})) {
                    while (countriesCursor.moveToNext())
                        countries.add(countriesCursor.getString(0));
                }
                trips.add(new Trip(id, cursor.getString(1), parseDate(cursor, 2), parseDate(cursor, 3),
                    cursor.getInt(4), cursor.getString(5), countries));
            }
        }
        return trips;
    }

    private static @Nullable LocalDate parseDate(Cursor cursor, int column) {
        return cursor.isNull(column) ? null : LocalDate.parse(cursor.getString(column));
    }

    public @Nullable Trip getTrip(long id) {
        for (var trip : getTrips()) {
            if (trip.id() == id)
                return trip;
        }
        return null;
    }

    /// Saves a trip and marks its countries as visited, a country gets the year of its first trip
    public long saveTrip(Trip trip) {
        var db = helper.getWritableDatabase();
        long id;
        db.beginTransaction();
        try {
            id = insertTrip(db, profileId, trip);
            for (var country : trip.countries()) {
                var place = getPlace(Place.TYPE_COUNTRY, country);
                var status = place != null ? place.status() : Place.STATUS_NONE;
                var year = place != null ? place.year() : null;
                var startDate = trip.startDate();
                if (startDate != null && (year == null || startDate.getYear() < year))
                    year = startDate.getYear();
                save(new Place(Place.TYPE_COUNTRY, country,
                    status == Place.STATUS_NONE || status == Place.STATUS_WISHLIST ? Place.STATUS_VISITED : status,
                    year, place != null ? place.note() : null));
            }
            db.setTransactionSuccessful();
        } finally {
            db.endTransaction();
        }
        notifyChanged();
        return id;
    }

    private static long insertTrip(SQLiteDatabase db, long profileId, Trip trip) {
        var values = new ContentValues();
        if (trip.id() != 0)
            values.put("id", trip.id());
        values.put("profile_id", profileId);
        values.put("name", trip.name());
        var startDate = trip.startDate();
        var endDate = trip.endDate();
        values.put("start_date", startDate != null ? startDate.toString() : null);
        values.put("end_date", endDate != null ? endDate.toString() : null);
        values.put("transport", trip.transport());
        values.put("note", trip.note());
        var id = db.insertWithOnConflict("trips", null, values, SQLiteDatabase.CONFLICT_REPLACE);
        db.delete("trip_countries", "trip_id = ?", new String[] {String.valueOf(id)});
        for (var country : trip.countries()) {
            var countryValues = new ContentValues();
            countryValues.put("trip_id", id);
            countryValues.put("country", country);
            db.insert("trip_countries", null, countryValues);
        }
        return id;
    }

    public void deleteTrip(long id) {
        var db = helper.getWritableDatabase();
        var args = new String[] {String.valueOf(id)};
        db.delete("trip_countries", "trip_id = ?", args);
        db.delete("trips", "id = ?", args);
        notifyChanged();
    }

    // MARK: Backup
    /// A profile read from a backup, for importing or for comparing with a friend
    public static record BackupProfile(String name, List<Place> places, List<Trip> trips) {
        public List<Map<String, Place>> placesByType() {
            var byType = emptyPlaces();
            for (var place : places)
                byType.get(place.type()).put(place.code(), place);
            return byType;
        }
    }

    public JSONObject exportBackup() throws JSONException {
        var db = helper.getReadableDatabase();
        var profilesJson = new JSONArray();
        for (var profile : getProfiles()) {
            var placesJson = new JSONArray();
            for (var byType : loadPlaces(profile.id())) {
                for (var place : byType.values()) {
                    placesJson.put(new JSONObject()
                            .put("type", place.type())
                            .put("code", place.code())
                            .put("status", place.status())
                            .putOpt("year", place.year())
                            .putOpt("note", place.note()));
                }
            }
            var tripsJson = new JSONArray();
            for (var trip : loadTrips(db, profile.id())) {
                var startDate = trip.startDate();
                var endDate = trip.endDate();
                tripsJson.put(new JSONObject()
                        .put("name", trip.name())
                        .putOpt("start_date", startDate != null ? startDate.toString() : null)
                        .putOpt("end_date", endDate != null ? endDate.toString() : null)
                        .put("transport", trip.transport())
                        .putOpt("note", trip.note())
                        .put("countries", new JSONArray(trip.countries())));
            }
            profilesJson.put(
                new JSONObject().put("name", profile.name()).put("places", placesJson).put("trips", tripsJson));
        }
        return new JSONObject().put("app", BACKUP_APP).put("version", BACKUP_VERSION).put("profiles", profilesJson);
    }

    public static List<BackupProfile> readBackup(Context context, Uri uri) throws IOException, JSONException {
        var bytes = new ByteArrayOutputStream();
        try (var inputStream = context.getContentResolver().openInputStream(uri)) {
            if (inputStream == null)
                throw new IOException("Can't open the backup");
            // InputStream.readAllBytes needs Android 13
            var buffer = new byte[8192];
            int length;
            while ((length = inputStream.read(buffer)) != -1)
                bytes.write(buffer, 0, length);
        }
        var json = new JSONObject(new String(bytes.toByteArray(), StandardCharsets.UTF_8));
        if (!json.optString("app").equals(BACKUP_APP))
            throw new JSONException("Not a PlaatPlaces backup");
        var profiles = new ArrayList<BackupProfile>();
        var profilesJson = json.getJSONArray("profiles");
        for (var i = 0; i < profilesJson.length(); i++) {
            var profileJson = profilesJson.getJSONObject(i);
            var places = new ArrayList<Place>();
            var placesJson = profileJson.getJSONArray("places");
            for (var j = 0; j < placesJson.length(); j++) {
                var placeJson = placesJson.getJSONObject(j);
                var type = placeJson.getInt("type");
                if (type < 0 || type >= Place.TYPE_COUNT)
                    continue;
                places.add(new Place(type, placeJson.getString("code"), placeJson.getInt("status"),
                    placeJson.has("year") ? placeJson.getInt("year") : null,
                    placeJson.has("note") ? placeJson.getString("note") : null));
            }
            var trips = new ArrayList<Trip>();
            var tripsJson = profileJson.optJSONArray("trips");
            for (var j = 0; tripsJson != null && j < tripsJson.length(); j++) {
                var tripJson = tripsJson.getJSONObject(j);
                var countries = new ArrayList<String>();
                var countriesJson = tripJson.getJSONArray("countries");
                for (var k = 0; k < countriesJson.length(); k++)
                    countries.add(countriesJson.getString(k));
                trips.add(new Trip(0, tripJson.getString("name"), parseDate(tripJson, "start_date"),
                    parseDate(tripJson, "end_date"), tripJson.getInt("transport"),
                    tripJson.has("note") ? tripJson.getString("note") : null, countries));
            }
            profiles.add(new BackupProfile(profileJson.getString("name"), places, trips));
        }
        return profiles;
    }

    private static @Nullable LocalDate parseDate(JSONObject json, String key) throws JSONException {
        if (!json.has(key))
            return null;
        try {
            return LocalDate.parse(json.getString(key));
        } catch (DateTimeParseException exception) {
            throw new JSONException("Invalid date: " + json.getString(key));
        }
    }

    /// Imports the profiles of a backup, a profile with the same name is replaced
    public void importBackup(List<BackupProfile> backupProfiles) {
        var db = helper.getWritableDatabase();
        // Profiles can have the same name, so never replace one that was just imported
        var importedIds = new HashSet<Long>();
        db.beginTransaction();
        try {
            for (var backupProfile : backupProfiles) {
                long id = 0;
                for (var profile : getProfiles()) {
                    if (id == 0 && profile.name().equals(backupProfile.name()) && !importedIds.contains(profile.id()))
                        id = profile.id();
                }
                if (id != 0) {
                    clearProfile(db, id);
                } else {
                    id = addProfile(backupProfile.name());
                }
                importedIds.add(id);
                for (var place : backupProfile.places())
                    insertPlace(db, id, place);
                for (var trip : backupProfile.trips())
                    insertTrip(db, id, trip);
            }
            db.setTransactionSuccessful();
        } finally {
            db.endTransaction();
        }
        setProfile(profileId);
    }
}
