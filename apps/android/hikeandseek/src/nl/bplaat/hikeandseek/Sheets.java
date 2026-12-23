/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.hikeandseek;

import java.util.ArrayList;
import java.util.List;

import android.content.ContentValues;
import android.content.Context;
import android.database.Cursor;
import android.database.sqlite.SQLiteDatabase;
import android.database.sqlite.SQLiteOpenHelper;

import nl.bplaat.hikeandseek.models.Sheet;

import org.json.JSONArray;
import org.json.JSONException;
import org.jspecify.annotations.Nullable;

/// The saved sheets
public class Sheets extends SQLiteOpenHelper {
    private static final String COLUMNS = "id, name, created_at, points, square_x, square_y, suffix";

    private static @Nullable Sheets instance;

    public static Sheets get(Context context) {
        var sheets = instance;
        if (sheets == null) {
            sheets = new Sheets(context.getApplicationContext());
            instance = sheets;
        }
        return sheets;
    }

    private Sheets(Context context) {
        super(context, "sheets.db", null, 1);
    }

    @Override
    public void onCreate(SQLiteDatabase db) {
        db.execSQL("CREATE TABLE sheets (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL, "
            + "created_at INTEGER NOT NULL, points TEXT NOT NULL, square_x INTEGER, square_y INTEGER, "
            + "suffix TEXT NOT NULL)");
    }

    @Override
    public void onUpgrade(SQLiteDatabase db, int oldVersion, int newVersion) {}

    public List<Sheet> getAll() {
        var sheets = new ArrayList<Sheet>();
        try (var cursor = getReadableDatabase().rawQuery("SELECT " + COLUMNS + " FROM sheets ORDER BY id DESC", null)) {
            while (cursor.moveToNext())
                sheets.add(read(cursor));
        }
        return sheets;
    }

    public @Nullable Sheet get(long id) {
        try (var cursor = getReadableDatabase().rawQuery(
                 "SELECT " + COLUMNS + " FROM sheets WHERE id = ?", new String[] {String.valueOf(id)})) {
            return cursor.moveToNext() ? read(cursor) : null;
        }
    }

    private static Sheet read(Cursor cursor) {
        try {
            return new Sheet(cursor.getLong(0), cursor.getString(1), cursor.getLong(2),
                Sheet.parsePoints(new JSONArray(cursor.getString(3))),
                cursor.isNull(4) ? null : new int[] {cursor.getInt(4), cursor.getInt(5)}, cursor.getString(6));
        } catch (JSONException exception) {
            throw new IllegalStateException(exception);
        }
    }

    /// Insert or update a sheet, a new sheet has id 0
    public void save(Sheet sheet) {
        var values = new ContentValues();
        values.put("name", sheet.name);
        values.put("created_at", sheet.createdAt);
        try {
            values.put("points", sheet.pointsJson().toString());
        } catch (JSONException exception) {
            throw new IllegalStateException(exception);
        }
        var square = sheet.square;
        values.put("square_x", square != null ? square[0] : null);
        values.put("square_y", square != null ? square[1] : null);
        values.put("suffix", sheet.suffix);
        if (sheet.id == 0)
            sheet.id = getWritableDatabase().insertOrThrow("sheets", null, values);
        else
            getWritableDatabase().update("sheets", values, "id = ?", new String[] {String.valueOf(sheet.id)});
    }

    public void delete(long id) {
        getWritableDatabase().delete("sheets", "id = ?", new String[] {String.valueOf(id)});
    }
}
