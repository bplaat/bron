/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.hikeandseek.activities;

import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Comparator;
import java.util.List;
import java.util.Locale;
import java.util.Objects;
import java.util.function.BooleanSupplier;
import java.util.stream.Collectors;

import android.app.AlertDialog;
import android.content.ActivityNotFoundException;
import android.content.Context;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.text.Editable;
import android.text.InputType;
import android.text.TextWatcher;
import android.view.Gravity;
import android.view.LayoutInflater;
import android.view.MenuItem;
import android.view.View;
import android.widget.Button;
import android.widget.EditText;
import android.widget.PopupMenu;
import android.widget.TextView;
import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.contract.ActivityResultContracts;
import androidx.core.content.FileProvider;
import androidx.recyclerview.widget.RecyclerView;

import nl.bplaat.hikeandseek.Native;
import nl.bplaat.hikeandseek.R;
import nl.bplaat.hikeandseek.Scanner;
import nl.bplaat.hikeandseek.Sheets;
import nl.bplaat.hikeandseek.components.PointsAdapter;
import nl.bplaat.hikeandseek.models.Area;
import nl.bplaat.hikeandseek.models.Place;
import nl.bplaat.hikeandseek.models.Point;
import nl.bplaat.hikeandseek.models.Region;
import nl.bplaat.hikeandseek.models.Sheet;
import nl.plaatsoft.android.maps.LatLng;
import nl.plaatsoft.android.maps.MapView;
import nl.plaatsoft.android.maps.Marker;
import nl.plaatsoft.android.material.EdgeToEdgeUtils;
import nl.plaatsoft.android.material.Snackbar;

import org.jspecify.annotations.Nullable;

/// The checkpoints of a sheet on a map and in a list, to check, edit and export as GPX
public class SheetActivity
    extends BaseActivity implements PopupMenu.OnMenuItemClickListener, PointsAdapter.OnPointClickListener {
    private static final String EXTRA_ID = "id";
    private static final String GPX_TYPE = "application/gpx+xml";
    private final ActivityResultLauncher<String> saveLauncher =
        registerForActivityResult(new ActivityResultContracts.CreateDocument(GPX_TYPE), this::saveGpx);

    private @SuppressWarnings({"null", "NullAway.Init"}) Sheet sheet;
    private @SuppressWarnings({"null", "NullAway.Init"}) Area area;
    private @SuppressWarnings({"null", "NullAway.Init"}) RecyclerView list;
    private @SuppressWarnings({"null", "NullAway.Init"}) MapView mapView;
    private @SuppressWarnings({"null", "NullAway.Init"}) View header;
    private @SuppressWarnings({"null", "NullAway.Init"}) PointsAdapter adapter;
    private boolean onlyWarnings = false;
    // The map shows the regions to choose from instead of the checkpoints
    private boolean choosing = false;
    private String shownOnMap = "";

    public static void open(Context context, long id) {
        context.startActivity(new Intent(context, SheetActivity.class).putExtra(EXTRA_ID, id));
    }

    @Override
    public void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        var savedSheet = Sheets.get(this).get(getIntent().getLongExtra(EXTRA_ID, 0));
        if (savedSheet == null) {
            finish();
            return;
        }
        sheet = savedSheet;
        setContentView(R.layout.activity_sheet);
        list = findViewById(R.id.sheet_points_list);
        EdgeToEdgeUtils.applyWindowInsets(getWindow(), list);

        findViewById(R.id.sheet_back_button).setOnClickListener(view -> finish());
        findViewById(R.id.sheet_share_button).setOnClickListener(view -> withArea(this::shareGpx));
        findViewById(R.id.sheet_options_button).setOnClickListener(view -> {
            var optionsMenu = new PopupMenu(this, view, Gravity.TOP | Gravity.RIGHT);
            optionsMenu.getMenuInflater().inflate(R.menu.sheet_options, optionsMenu.getMenu());
            optionsMenu.getMenu().findItem(R.id.menu_sheet_digits).setVisible(!area.complete());
            optionsMenu.setOnMenuItemClickListener(this);
            optionsMenu.show();
        });

        mapView = findViewById(R.id.sheet_map);
        header = LayoutInflater.from(this).inflate(R.layout.view_sheet_header, list, false);
        var sideButton = header.findViewById(R.id.sheet_side_button);
        sideButton.setVisibility(Scanner.isAvailable(this) ? View.VISIBLE : View.GONE);
        sideButton.setOnClickListener(view -> ScanActivity.open(this, sheet.id));
        header.findViewById(R.id.sheet_area_button).setOnClickListener(view -> {
            choosing = !choosing;
            update();
        });
        header.findViewById(R.id.sheet_warnings_chip).setOnClickListener(view -> {
            onlyWarnings = !onlyWarnings;
            update();
        });
        adapter = new PointsAdapter(header, this);
        list.setAdapter(adapter);
        update();
    }

    // Another side can be added to the sheet
    @Override
    protected void onRestart() {
        super.onRestart();
        var savedSheet = Sheets.get(this).get(sheet.id);
        if (savedSheet != null) {
            sheet = savedSheet;
            choosing = false;
            update();
        }
    }

    private void save() {
        Sheets.get(this).save(sheet);
        update();
    }

    private void update() {
        area = Native.resolve(sheet);
        choosing |= area.town() == null;
        ((TextView)findViewById(R.id.sheet_title)).setText(sheet.name);
        updateMap();

        var warnings = new ArrayList<Integer>();
        var all = new ArrayList<Integer>();
        for (var i = 0; i < sheet.points.size(); i++) {
            all.add(i);
            if (PointsAdapter.warningOf(sheet.points.get(i), area.places().get(i)) != 0)
                warnings.add(i);
        }
        if (warnings.isEmpty())
            onlyWarnings = false;
        adapter.setPoints(sheet.points, area.places(), area.town() != null, onlyWarnings ? warnings : all);

        var count = sheet.points.size();
        ((TextView)header.findViewById(R.id.sheet_count_label))
            .setText(getResources().getQuantityString(R.plurals.checkpoints, count, count));
        TextView chip = header.findViewById(R.id.sheet_warnings_chip);
        chip.setText(getString(R.string.sheet_warnings_chip, warnings.size()));
        chip.setVisibility(warnings.isEmpty() ? View.GONE : View.VISIBLE);
        chip.setSelected(onlyWarnings);
        TextView missing = header.findViewById(R.id.sheet_missing_label);
        missing.setText(getString(R.string.sheet_missing_label, String.join(", ", area.missing())));
        missing.setVisibility(area.missing().isEmpty() ? View.GONE : View.VISIBLE);

        ((TextView)header.findViewById(R.id.sheet_area_label))
            .setText(
                choosing ? getString(R.string.sheet_choose_label) : getString(R.string.sheet_area_label, area.town()));
        Button areaButton = header.findViewById(R.id.sheet_area_button);
        areaButton.setText(choosing ? R.string.dialog_cancel_button : R.string.sheet_area_button);
        areaButton.setVisibility(area.town() != null && !area.complete() ? View.VISIBLE : View.GONE);
    }

    private void showMessage(int messageId) {
        Snackbar.make(findViewById(R.id.sheet_content), messageId, Snackbar.LENGTH_SHORT).show();
    }

    // MARK: Options menu
    @Override
    public boolean onMenuItemClick(MenuItem item) {
        var id = item.getItemId();
        if (id == R.id.menu_sheet_save)
            withArea(() -> saveLauncher.launch(fileName()));
        else if (id == R.id.menu_sheet_add)
            showPointDialog(-1);
        else if (id == R.id.menu_sheet_checked) {
            sheet.points.replaceAll(Point::checked);
            save();
        } else if (id == R.id.menu_sheet_rename)
            showRenameDialog();
        else if (id == R.id.menu_sheet_digits)
            showDigitsDialog();
        else if (id == R.id.menu_sheet_delete) {
            new AlertDialog.Builder(this)
                .setTitle(getString(R.string.sheet_delete_alert_title, sheet.name))
                .setMessage(R.string.sheet_delete_alert_message)
                .setPositiveButton(R.string.dialog_delete_button,
                    (dialog, which) -> {
                        Sheets.get(this).delete(sheet.id);
                        finish();
                    })
                .setNegativeButton(R.string.dialog_cancel_button, null)
                .show();
        } else
            return false;
        return true;
    }

    private void showRenameDialog() {
        var builder = new AlertDialog.Builder(this);
        var view = LayoutInflater.from(builder.getContext()).inflate(R.layout.dialog_rename, null);
        EditText input = view.findViewById(R.id.rename_input);
        input.setText(sheet.name);
        input.setSelection(sheet.name.length());
        builder.setTitle(R.string.menu_sheet_rename)
            .setView(view)
            .setPositiveButton(R.string.dialog_save_button,
                (dialog, which) -> {
                    var name = input.getText().toString().trim();
                    if (!name.isEmpty()) {
                        sheet.name = name;
                        save();
                    }
                })
            .setNegativeButton(R.string.dialog_cancel_button, null)
            .show();
    }

    // MARK: Area
    // Without an area the coordinates are not complete
    private void withArea(Runnable action) {
        if (area.town() != null)
            action.run();
        else
            showMessage(R.string.sheet_no_area_message);
    }

    private void chooseRegion(Region region) {
        sheet.square = new int[] {region.squareX(), region.squareY()};
        choosing = false;
        save();
    }

    private void updateMap() {
        if (choosing) {
            var regions = area.regions();
            var color = getColor(R.color.accent_color);
            mapView.setMarkers(regions.stream()
                    .map(region -> new Marker(region.position(), region.town(), color))
                    .collect(Collectors.toList()));
            mapView.setOnMarkerClickListener(index -> chooseRegion(regions.get(index)));
            mapView.setOnMapClickListener(position
                -> regions.stream()
                    .min(Comparator.comparingDouble(region -> region.position().distanceTo(position)))
                    .ifPresent(this::chooseRegion));
            fitMap(regions.stream().map(Region::position).collect(Collectors.toList()));
            return;
        }
        var places = area.places();
        var markers = new ArrayList<Marker>();
        for (var i = 0; i < places.size(); i++) {
            var place = places.get(i);
            markers.add(new Marker(place.position(), sheet.points.get(i).id(), place.color()));
        }
        mapView.setMarkers(markers);
        mapView.setOnMarkerClickListener(this::onMarkerClick);
        mapView.setOnMapClickListener(null);
        // A misread place far away would make the others small
        fitMap(places.stream().filter(place -> !place.outlier()).map(Place::position).collect(Collectors.toList()));
    }

    // Only move the map when it shows something else, so an edit keeps the view of the user
    private void fitMap(List<LatLng> positions) {
        var shown = choosing + " " + Arrays.toString(sheet.square) + " " + sheet.points.size();
        if (!shown.equals(shownOnMap))
            mapView.fitPositions(positions);
        shownOnMap = shown;
    }

    private void onMarkerClick(int index) {
        var position = adapter.positionOf(index);
        if (position != -1)
            list.scrollToPosition(position);
        onPointClick(index);
    }

    private void showDigitsDialog() {
        var builder = new AlertDialog.Builder(this);
        var view = LayoutInflater.from(builder.getContext()).inflate(R.layout.dialog_digits, null);
        EditText xInput = view.findViewById(R.id.digits_x_input);
        EditText yInput = view.findViewById(R.id.digits_y_input);
        EditText suffixInput = view.findViewById(R.id.digits_suffix_input);
        var square = sheet.square;
        if (square != null) {
            xInput.setText(String.valueOf(square[0]));
            yInput.setText(String.valueOf(square[1]));
        }
        suffixInput.setText(sheet.suffix);
        var dialog = builder.setTitle(R.string.menu_sheet_digits)
                         .setView(view)
                         .setPositiveButton(R.string.dialog_save_button,
                             (which, button) -> {
                                 sheet.square = new int[] {Integer.parseInt(xInput.getText().toString()),
                                     Integer.parseInt(yInput.getText().toString())};
                                 choosing = false;
                                 sheet.suffix = suffixInput.getText().toString();
                                 save();
                             })
                         .setNegativeButton(R.string.dialog_cancel_button, null)
                         .show();
        enableWhen(dialog, () -> xInput.length() > 0 && yInput.length() > 0, xInput, yInput);
    }

    // MARK: Points
    @Override
    public void onPointClick(int index) {
        showPointDialog(index);
    }

    @Override
    public void onPointMapClick(int index) {
        withArea(() -> openMap(index));
    }

    private void openMap(int index) {
        var position = area.places().get(index).position();
        var coordinates = String.format(Locale.ROOT, "%.6f,%.6f", position.latitude(), position.longitude());
        var uri = Uri.parse(
            "geo:" + coordinates + "?q=" + coordinates + "(" + Uri.encode(sheet.points.get(index).id()) + ")");
        try {
            startActivity(new Intent(Intent.ACTION_VIEW, uri));
        } catch (ActivityNotFoundException exception) {
            showMessage(R.string.sheet_no_map_app_message);
        }
    }

    // Edit the point with this index or add a new one when it is -1
    private void showPointDialog(int index) {
        var builder = new AlertDialog.Builder(this);
        var view = LayoutInflater.from(builder.getContext()).inflate(R.layout.dialog_point, null);
        EditText idInput = view.findViewById(R.id.point_id_input);
        EditText xInput = view.findViewById(R.id.point_x_input);
        EditText yInput = view.findViewById(R.id.point_y_input);
        EditText descriptionInput = view.findViewById(R.id.point_description_input);
        // Other coordinates than RD digits have letters and marks
        if (!sheet.points.stream().allMatch(Point::isRd)) {
            var type = InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS;
            xInput.setInputType(type);
            yInput.setInputType(type);
        }
        if (index != -1) {
            var point = sheet.points.get(index);
            idInput.setText(point.id());
            xInput.setText(point.x());
            yInput.setText(point.y());
            descriptionInput.setText(point.description());
        }
        builder.setTitle(index != -1 ? R.string.sheet_edit_title : R.string.menu_sheet_add)
            .setView(view)
            .setPositiveButton(R.string.dialog_save_button,
                (dialog, which) -> {
                    var point = new Point(idInput.getText().toString().trim(), xInput.getText().toString().trim(),
                        yInput.getText().toString().trim(), descriptionInput.getText().toString().trim(), false);
                    if (index != -1)
                        sheet.points.set(index, point);
                    else
                        sheet.points.add(point);
                    save();
                })
            .setNegativeButton(R.string.dialog_cancel_button, null);
        if (index != -1) {
            builder.setNeutralButton(R.string.dialog_delete_button, (dialog, which) -> {
                sheet.points.remove(index);
                save();
            });
        }
        enableWhen(builder.show(),
            () -> Native.isCoordinate(xInput.getText().toString(), yInput.getText().toString()), xInput, yInput);
    }

    // Only allow to save when the text of the inputs is valid
    private static void enableWhen(AlertDialog dialog, BooleanSupplier isValid, EditText... inputs) {
        var button = dialog.getButton(AlertDialog.BUTTON_POSITIVE);
        var watcher = new TextWatcher() {
            @Override
            public void beforeTextChanged(CharSequence text, int start, int count, int after) {}

            @Override
            public void onTextChanged(CharSequence text, int start, int before, int count) {}

            @Override
            public void afterTextChanged(Editable text) {
                button.setEnabled(isValid.getAsBoolean());
            }
        };
        for (var input : inputs)
            input.addTextChangedListener(watcher);
        watcher.afterTextChanged(inputs[0].getText());
    }

    // MARK: GPX
    private String fileName() {
        return sheet.name.replaceAll("[^\\p{L}\\p{N}]+", "-") + ".gpx";
    }

    private void shareGpx() {
        var directory = new File(getCacheDir(), "shared");
        try {
            if (!directory.exists() && !directory.mkdirs())
                throw new IOException("Can't create the shared directory");
            var file = new File(directory, fileName());
            try (var outputStream = new FileOutputStream(file)) {
                outputStream.write(Native.toGpx(sheet).getBytes(StandardCharsets.UTF_8));
            }
            var intent =
                new Intent(Intent.ACTION_SEND)
                    .setType(GPX_TYPE)
                    .putExtra(Intent.EXTRA_STREAM, FileProvider.getUriForFile(this, getPackageName() + ".files", file))
                    .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
            startActivity(Intent.createChooser(intent, null));
        } catch (IOException exception) {
            showMessage(R.string.sheet_save_error_message);
        }
    }

    private void saveGpx(@Nullable Uri uri) {
        if (uri == null)
            return;
        try (var outputStream = Objects.requireNonNull(getContentResolver().openOutputStream(uri, "wt"))) {
            outputStream.write(Native.toGpx(sheet).getBytes(StandardCharsets.UTF_8));
            showMessage(R.string.sheet_saved_message);
        } catch (IOException exception) {
            showMessage(R.string.sheet_save_error_message);
        }
    }
}
