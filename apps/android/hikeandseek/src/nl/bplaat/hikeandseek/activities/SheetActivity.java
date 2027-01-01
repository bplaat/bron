/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.hikeandseek.activities;

import static nl.plaatsoft.android.signals.Bindings.bind;
import static nl.plaatsoft.android.signals.Bindings.input;
import static nl.plaatsoft.android.signals.Bindings.text;
import static nl.plaatsoft.android.signals.Bindings.visible;
import static nl.plaatsoft.android.signals.Signals.computed;
import static nl.plaatsoft.android.signals.Signals.effect;
import static nl.plaatsoft.android.signals.Signals.signal;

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
import java.util.function.Consumer;
import java.util.stream.Collectors;
import java.util.stream.IntStream;

import android.app.AlertDialog;
import android.content.ActivityNotFoundException;
import android.content.Context;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.text.InputType;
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
import nl.plaatsoft.android.maps.MapView;
import nl.plaatsoft.android.maps.Marker;
import nl.plaatsoft.android.material.EdgeToEdgeUtils;
import nl.plaatsoft.android.material.Snackbar;
import nl.plaatsoft.android.signals.Computed;
import nl.plaatsoft.android.signals.Signal;

import org.jspecify.annotations.Nullable;

/// The checkpoints of a sheet on a map and in a list, to check, edit and export as GPX
public class SheetActivity
    extends BaseActivity implements PopupMenu.OnMenuItemClickListener, PointsAdapter.OnPointClickListener {
    private static final String EXTRA_ID = "id";
    private static final String GPX_TYPE = "application/gpx+xml";
    private final ActivityResultLauncher<String> saveLauncher =
        registerForActivityResult(new ActivityResultContracts.CreateDocument(GPX_TYPE), this::saveGpx);

    private @SuppressWarnings({"null", "NullAway.Init"}) Sheet sheet;
    // Changes when the sheet is saved or loaded again, the area is resolved from the sheet then
    private final Signal<Integer> version = signal(0);
    private final Computed<Area> area = computed(() -> {
        version.get();
        return Native.resolve(sheet);
    });
    private final Signal<Boolean> onlyWarnings = signal(false);
    private @SuppressWarnings({"null", "NullAway.Init"}) RecyclerView list;
    private @SuppressWarnings({"null", "NullAway.Init"}) MapView mapView;
    private @SuppressWarnings({"null", "NullAway.Init"}) PointsAdapter adapter;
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
            optionsMenu.getMenu().findItem(R.id.menu_sheet_digits).setVisible(!area.get().complete());
            optionsMenu.setOnMenuItemClickListener(this);
            optionsMenu.show();
        });

        mapView = findViewById(R.id.sheet_map);
        var header = LayoutInflater.from(this).inflate(R.layout.view_sheet_header, list, false);
        var sideButton = header.findViewById(R.id.sheet_side_button);
        sideButton.setVisibility(Scanner.isAvailable(this) ? View.VISIBLE : View.GONE);
        sideButton.setOnClickListener(view -> ScanActivity.open(this, sheet.id));
        header.findViewById(R.id.sheet_area_button).setOnClickListener(view -> showAreaDialog());
        TextView chip = header.findViewById(R.id.sheet_warnings_chip);
        chip.setOnClickListener(view -> onlyWarnings.set(!onlyWarnings.get()));
        adapter = new PointsAdapter(header, this);
        list.setAdapter(adapter);

        // Header, map and checkpoints
        text(findViewById(R.id.sheet_title), () -> {
            version.get();
            return sheet.name;
        });
        effect(this::updateMap);
        var warnings = computed(() -> {
            var places = area.get().places();
            var indexes = new ArrayList<Integer>();
            for (var i = 0; i < sheet.points.size(); i++) {
                if (PointsAdapter.warningOf(sheet.points.get(i), places.get(i)) != 0)
                    indexes.add(i);
            }
            return indexes;
        });
        effect(() -> {
            if (warnings.get().isEmpty())
                onlyWarnings.set(false);
        });
        effect(() -> {
            var area = this.area.get();
            var shown = onlyWarnings.get()
                ? warnings.get()
                : IntStream.range(0, sheet.points.size()).boxed().collect(Collectors.toList());
            adapter.setPoints(sheet.points, area.places(), area.town() != null, shown);
        });
        text(header.findViewById(R.id.sheet_count_label), () -> {
            version.get();
            var count = sheet.points.size();
            return getResources().getQuantityString(R.plurals.checkpoints, count, count);
        });
        text(chip, () -> getString(R.string.sheet_warnings_chip, warnings.get().size()));
        visible(chip, () -> !warnings.get().isEmpty());
        bind(chip, View::setSelected, onlyWarnings);
        TextView missing = header.findViewById(R.id.sheet_missing_label);
        text(missing, () -> getString(R.string.sheet_missing_label, String.join(", ", area.get().missing())));
        visible(missing, () -> !area.get().missing().isEmpty());
        text(header.findViewById(R.id.sheet_area_label), () -> {
            var town = area.get().town();
            return town == null ? getString(R.string.sheet_choose_label) : getString(R.string.sheet_area_label, town);
        });
        Button areaButton = header.findViewById(R.id.sheet_area_button);
        text(areaButton,
            () -> getText(area.get().town() == null ? R.string.sheet_choose_button : R.string.sheet_area_button));
        visible(areaButton, () -> !area.get().complete());
        if (area.get().town() == null)
            showAreaDialog();
    }

    // Another side can be added to the sheet
    @Override
    protected void onRestart() {
        super.onRestart();
        var savedSheet = Sheets.get(this).get(sheet.id);
        if (savedSheet != null) {
            sheet = savedSheet;
            update();
        }
    }

    private void save() {
        Sheets.get(this).save(sheet);
        update();
    }

    private void update() {
        version.set(version.peek() + 1);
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
        if (area.get().town() != null)
            action.run();
        else
            showAreaDialog();
    }

    // Choose the region of the hike on a map with the places where it can be
    private void showAreaDialog() {
        var builder = new AlertDialog.Builder(this);
        var view = LayoutInflater.from(builder.getContext()).inflate(R.layout.dialog_area, null);
        var dialog = builder.setTitle(R.string.area_title)
                         .setView(view)
                         .setNegativeButton(R.string.dialog_cancel_button, null)
                         .show();
        var regions = area.get().regions();
        Consumer<Region> choose = region -> {
            sheet.square = new int[] {region.squareX(), region.squareY()};
            save();
            dialog.dismiss();
        };
        MapView areaMap = view.findViewById(R.id.area_map);
        var color = getColor(R.color.accent_color);
        areaMap.setMarkers(regions.stream()
                .map(region -> new Marker(region.position(), region.town(), color))
                .collect(Collectors.toList()));
        areaMap.setOnMarkerClickListener(index -> choose.accept(regions.get(index)));
        areaMap.setOnMapClickListener(position
            -> regions.stream()
                .min(Comparator.comparingDouble(region -> region.position().distanceTo(position)))
                .ifPresent(choose));
        areaMap.fitMarkers();
    }

    private void updateMap() {
        // Without an area the places of the checkpoints are not known
        var places = area.get().town() != null ? area.get().places() : List.<Place>of();
        var markers = new ArrayList<Marker>();
        for (var i = 0; i < places.size(); i++) {
            var place = places.get(i);
            markers.add(new Marker(place.position(), sheet.points.get(i).id(), place.color()));
        }
        mapView.setMarkers(markers);
        mapView.setOnMarkerClickListener(this::onMarkerClick);
        // Only move the map when it shows something else, so an edit keeps the view of the user
        var shown = Arrays.toString(sheet.square) + " " + sheet.points.size();
        if (!shown.equals(shownOnMap)) {
            // A misread place far away would make the others small
            mapView.fitPositions(
                places.stream().filter(place -> !place.outlier()).map(Place::position).collect(Collectors.toList()));
        }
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
        var position = area.get().places().get(index).position();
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
        var texts = new ArrayList<Signal<String>>();
        for (var input : inputs) {
            var text = signal(input.getText().toString());
            input(input, text);
            texts.add(text);
        }
        bind(dialog.getButton(AlertDialog.BUTTON_POSITIVE), View::setEnabled, () -> {
            texts.forEach(Signal::get);
            return isValid.getAsBoolean();
        });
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
