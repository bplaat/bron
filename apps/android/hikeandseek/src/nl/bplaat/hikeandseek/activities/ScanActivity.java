/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.hikeandseek.activities;

import static nl.plaatsoft.android.signals.Bindings.bind;
import static nl.plaatsoft.android.signals.Bindings.text;
import static nl.plaatsoft.android.signals.Bindings.visible;
import static nl.plaatsoft.android.signals.Signals.signal;

import java.io.IOException;
import java.util.Arrays;
import java.util.Comparator;
import java.util.List;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

import android.Manifest;
import android.app.AlertDialog;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.graphics.ImageFormat;
import android.graphics.Matrix;
import android.graphics.RectF;
import android.graphics.SurfaceTexture;
import android.hardware.SensorManager;
import android.hardware.camera2.CameraAccessException;
import android.hardware.camera2.CameraCaptureSession;
import android.hardware.camera2.CameraCharacteristics;
import android.hardware.camera2.CameraDevice;
import android.hardware.camera2.CameraManager;
import android.hardware.camera2.CaptureFailure;
import android.hardware.camera2.CaptureRequest;
import android.hardware.camera2.TotalCaptureResult;
import android.media.ImageReader;
import android.os.Bundle;
import android.os.Handler;
import android.os.HandlerThread;
import android.os.SystemClock;
import android.util.Log;
import android.util.Size;
import android.view.Surface;
import android.view.TextureView;
import android.view.View;
import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.contract.ActivityResultContracts;

import nl.bplaat.hikeandseek.Native;
import nl.bplaat.hikeandseek.PhotoGuide;
import nl.bplaat.hikeandseek.R;
import nl.bplaat.hikeandseek.Scanner;
import nl.bplaat.hikeandseek.Sheets;
import nl.bplaat.hikeandseek.models.Scan;
import nl.bplaat.hikeandseek.models.Sheet;
import nl.plaatsoft.android.material.EdgeToEdgeUtils;
import nl.plaatsoft.android.material.Snackbar;
import nl.plaatsoft.android.signals.Signal;

import org.jspecify.annotations.Nullable;

/// Takes a photo of a sheet and saves the checkpoints on it as a new sheet or adds them to an existing one
public class ScanActivity extends BaseActivity implements TextureView.SurfaceTextureListener {
    private static final String TAG = "ScanActivity";
    private static final String EXTRA_SHEET_ID = "sheet_id";
    // The long side of the photo, the scanner scales it down to its own size
    private static final int MIN_PHOTO_WIDTH = 3200;
    private static final int MAX_PREVIEW_WIDTH = 1920;
    // Take the photo after this time in milliseconds, also when it isn't sharp
    private static final long MAX_SHARP_DELAY = 2000;

    private static final ExecutorService executor = Executors.newSingleThreadExecutor();

    private final ActivityResultLauncher<String> permissionLauncher =
        registerForActivityResult(new ActivityResultContracts.RequestPermission(), granted -> {
            if (granted)
                openCamera();
            else
                showMessage(R.string.scan_permission_message);
        });

    private @SuppressWarnings({"null", "NullAway.Init"}) TextureView preview;
    private @Nullable HandlerThread cameraThread;
    private @Nullable Handler cameraHandler;
    private volatile @Nullable CameraDevice camera;
    private volatile @Nullable CameraCaptureSession session;
    private @Nullable ImageReader imageReader;
    private @Nullable Size previewSize;
    private volatile @Nullable Surface previewSurface;
    private boolean permissionRequested = false;
    private int sensorOrientation = 0;
    private final Signal<Boolean> hasTorch = signal(false);
    private final Signal<Boolean> torch = signal(false);
    // From the press on the button until the checkpoints are read
    private final Signal<Boolean> scanning = signal(false);
    private final Signal<PhotoGuide.State> guideState = signal(PhotoGuide.State.READY);
    private @Nullable AlertDialog readingDialog;
    private static int lastScanId = 0;
    private final PhotoGuide guide = new PhotoGuide();
    private volatile int photoOrientation = 0;
    // When the photo is taken at last, or 0 when there is none to take
    private volatile long photoDeadline = 0;

    /// Scan a new sheet when the id is 0 or another side of the sheet with this id
    public static void open(Context context, long sheetId) {
        context.startActivity(new Intent(context, ScanActivity.class).putExtra(EXTRA_SHEET_ID, sheetId));
    }

    @Override
    public void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_scan);
        EdgeToEdgeUtils.applyWindowInsets(getWindow());
        findViewById(R.id.scan_back_button).setOnClickListener(view -> finish());
        preview = findViewById(R.id.scan_preview);
        View photoButton = findViewById(R.id.scan_photo_button);
        photoButton.setOnClickListener(view -> takePhoto());
        bind(photoButton, View::setEnabled, () -> !scanning.get());
        View torchButton = findViewById(R.id.scan_torch_button);
        torchButton.setOnClickListener(view -> {
            torch.set(!torch.get());
            updatePreview();
        });
        visible(torchButton, hasTorch);
        bind(torchButton, View::setSelected, torch);
        text(findViewById(R.id.scan_hint_label),
            () -> getText(scanning.get() ? R.string.scan_taking_label : switch (guideState.get()) {
                case READY -> R.string.scan_hint_label;
                case DARK -> R.string.scan_dark_label;
                case UNFOCUSED -> R.string.scan_unfocused_label;
                case MOVING -> R.string.scan_moving_label;
            }));
        preview.setSurfaceTextureListener(this);
    }

    @Override
    public void onResume() {
        super.onResume();
        var thread = new HandlerThread("Camera");
        thread.start();
        cameraThread = thread;
        var handler = new Handler(thread.getLooper());
        cameraHandler = handler;
        guide.start(getSystemService(SensorManager.class), handler);
        if (preview.isAvailable())
            openCamera();
    }

    @Override
    public void onPause() {
        super.onPause();
        guide.stop(getSystemService(SensorManager.class));
        closeCamera();
        // A photo that is already taken is still read
        if (readingDialog == null)
            setScanning(false);
        if (cameraThread != null)
            cameraThread.quitSafely();
        cameraThread = null;
        cameraHandler = null;
    }

    @Override
    public void onDestroy() {
        if (readingDialog != null)
            readingDialog.cancel();
        super.onDestroy();
    }

    // MARK: Preview
    @Override
    public void onSurfaceTextureAvailable(SurfaceTexture surface, int width, int height) {
        openCamera();
    }

    @Override
    public void onSurfaceTextureSizeChanged(SurfaceTexture surface, int width, int height) {
        updatePreviewTransform();
    }

    @Override
    public boolean onSurfaceTextureDestroyed(SurfaceTexture surface) {
        return true;
    }

    @Override
    public void onSurfaceTextureUpdated(SurfaceTexture surface) {}

    // Camera frames are landscape, rotate them to the display and crop them to fill the view
    private void updatePreviewTransform() {
        var size = previewSize;
        var display = preview.getDisplay();
        if (size == null || display == null)
            return;
        var rotation = display.getRotation();
        var viewWidth = (float)preview.getWidth();
        var viewHeight = (float)preview.getHeight();
        var centerX = viewWidth / 2;
        var centerY = viewHeight / 2;
        var matrix = new Matrix();
        if (rotation == Surface.ROTATION_90 || rotation == Surface.ROTATION_270) {
            var viewRect = new RectF(0, 0, viewWidth, viewHeight);
            var bufferRect = new RectF(0, 0, size.getHeight(), size.getWidth());
            bufferRect.offset(centerX - bufferRect.centerX(), centerY - bufferRect.centerY());
            matrix.setRectToRect(viewRect, bufferRect, Matrix.ScaleToFit.FILL);
            var scale = Math.max(viewHeight / size.getHeight(), viewWidth / size.getWidth());
            matrix.postScale(scale, scale, centerX, centerY);
            matrix.postRotate(90 * (rotation - 2), centerX, centerY);
        } else {
            var contentWidth = (float)size.getHeight();
            var contentHeight = (float)size.getWidth();
            var scale = Math.max(viewWidth / contentWidth, viewHeight / contentHeight);
            matrix.setScale(contentWidth * scale / viewWidth, contentHeight * scale / viewHeight, centerX, centerY);
            if (rotation == Surface.ROTATION_180)
                matrix.postRotate(180, centerX, centerY);
        }
        preview.setTransform(matrix);
    }

    // MARK: Camera
    private void openCamera() {
        var handler = cameraHandler;
        if (camera != null || handler == null || readingDialog != null || !preview.isAvailable())
            return;
        if (checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) {
            if (!permissionRequested) {
                permissionRequested = true;
                permissionLauncher.launch(Manifest.permission.CAMERA);
            }
            return;
        }

        try {
            var manager = getSystemService(CameraManager.class);
            var cameraIds = manager.getCameraIdList();
            if (cameraIds.length == 0)
                throw new CameraAccessException(CameraAccessException.CAMERA_ERROR);
            var cameraId = cameraIds[0];
            for (var id : cameraIds) {
                var facing = manager.getCameraCharacteristics(id).get(CameraCharacteristics.LENS_FACING);
                if (facing != null && facing == CameraCharacteristics.LENS_FACING_BACK) {
                    cameraId = id;
                    break;
                }
            }
            var characteristics = manager.getCameraCharacteristics(cameraId);
            var orientation = characteristics.get(CameraCharacteristics.SENSOR_ORIENTATION);
            sensorOrientation = orientation != null ? orientation : 0;
            var flash = Boolean.TRUE.equals(characteristics.get(CameraCharacteristics.FLASH_INFO_AVAILABLE));
            runOnUiThread(() -> hasTorch.set(flash));
            var map = characteristics.get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP);
            if (map == null)
                throw new CameraAccessException(CameraAccessException.CAMERA_ERROR);
            var photoSize = choosePhotoSize(map.getOutputSizes(ImageFormat.JPEG));
            var photoAspect = (float)photoSize.getWidth() / photoSize.getHeight();
            previewSize =
                Arrays.stream(map.getOutputSizes(SurfaceTexture.class))
                    .filter(size -> size.getWidth() <= MAX_PREVIEW_WIDTH)
                    .min(Comparator
                            .comparingDouble(
                                (Size size) -> Math.abs((float)size.getWidth() / size.getHeight() - photoAspect))
                            .thenComparingInt(size -> - size.getWidth() * size.getHeight()))
                    .orElse(photoSize);
            runOnUiThread(this::updatePreviewTransform);

            var reader = ImageReader.newInstance(photoSize.getWidth(), photoSize.getHeight(), ImageFormat.JPEG, 1);
            reader.setOnImageAvailableListener(this::onImageAvailable, handler);
            imageReader = reader;
            manager.openCamera(cameraId, new CameraDevice.StateCallback() {
                @Override
                public void onOpened(CameraDevice device) {
                    camera = device;
                    startPreview(device, reader, handler);
                }

                @Override
                public void onDisconnected(CameraDevice device) {
                    onCameraLost(device);
                }

                @Override
                public void onError(CameraDevice device, int error) {
                    onCameraLost(device);
                }
            }, handler);
        } catch (CameraAccessException | SecurityException | IllegalArgumentException exception) {
            Log.e(TAG, "Can't open camera", exception);
            showMessage(R.string.scan_camera_error_message);
        }
    }

    @SuppressWarnings("deprecation")
    private void startPreview(CameraDevice device, ImageReader reader, Handler handler) {
        var texture = preview.getSurfaceTexture();
        var size = previewSize;
        if (texture == null || size == null)
            return;
        texture.setDefaultBufferSize(size.getWidth(), size.getHeight());
        var previewSurface = new Surface(texture);
        this.previewSurface = previewSurface;
        try {
            device.createCaptureSession(
                List.of(previewSurface, reader.getSurface()), new CameraCaptureSession.StateCallback() {
                    @Override
                    public void onConfigured(CameraCaptureSession session) {
                        ScanActivity.this.session = session;
                        updatePreview();
                    }

                    @Override
                    public void onConfigureFailed(CameraCaptureSession session) {
                        showMessage(R.string.scan_camera_error_message);
                    }
                }, handler);
        } catch (CameraAccessException | IllegalStateException exception) {
            Log.e(TAG, "Can't start preview", exception);
            showMessage(R.string.scan_camera_error_message);
        }
    }

    private void updatePreview() {
        var device = camera;
        var session = this.session;
        var previewSurface = this.previewSurface;
        if (device == null || session == null || previewSurface == null)
            return;
        try {
            var request = device.createCaptureRequest(CameraDevice.TEMPLATE_PREVIEW);
            request.addTarget(previewSurface);
            setCaptureOptions(request);
            session.setRepeatingRequest(request.build(), new PreviewCallback(), cameraHandler);
        } catch (CameraAccessException | IllegalStateException | IllegalArgumentException exception) {
            Log.e(TAG, "Can't start preview", exception);
        }
    }

    private void setCaptureOptions(CaptureRequest.Builder request) {
        request.set(CaptureRequest.CONTROL_AF_MODE, CaptureRequest.CONTROL_AF_MODE_CONTINUOUS_PICTURE);
        request.set(
            CaptureRequest.FLASH_MODE, torch.peek() ? CaptureRequest.FLASH_MODE_TORCH : CaptureRequest.FLASH_MODE_OFF);
    }

    // Another app took the camera or it failed, so a photo that is not taken yet never will be
    private void onCameraLost(CameraDevice device) {
        device.close();
        camera = null;
        session = null;
        runOnUiThread(() -> {
            if (readingDialog == null)
                setScanning(false);
        });
        showMessage(R.string.scan_camera_error_message);
    }

    private void closeCamera() {
        session = null;
        if (camera != null)
            camera.close();
        camera = null;
        if (imageReader != null)
            imageReader.close();
        imageReader = null;
    }

    // The smallest size that is large enough to read, in the shape of the whole camera sensor
    private static Size choosePhotoSize(Size[] sizes) {
        var area = Comparator.comparingInt((Size size) -> size.getWidth() * size.getHeight());
        var largest = Arrays.stream(sizes).max(area).orElseThrow(IllegalArgumentException::new);
        var aspect = (float)largest.getWidth() / largest.getHeight();
        return Arrays.stream(sizes)
            .filter(size -> size.getWidth() >= MIN_PHOTO_WIDTH)
            .filter(size -> Math.abs((float)size.getWidth() / size.getHeight() - aspect) < 0.05)
            .min(area)
            .orElse(largest);
    }

    // MARK: Photo
    private class PreviewCallback extends CameraCaptureSession.CaptureCallback {
        private PhotoGuide.@Nullable State state;

        @Override
        public void onCaptureCompleted(
            CameraCaptureSession session, CaptureRequest request, TotalCaptureResult result) {
            guide.update(result);
            if (state != guide.getState()) {
                var newState = guide.getState();
                state = newState;
                runOnUiThread(() -> guideState.set(newState));
            }
            var deadline = photoDeadline;
            if (deadline != 0 && (guide.isSharp() || SystemClock.elapsedRealtime() > deadline)) {
                photoDeadline = 0;
                capturePhoto(session);
            }
        }
    }

    // The photo is taken at the first sharp preview frame
    private void takePhoto() {
        var display = preview.getDisplay();
        if (scanning.get() || session == null || display == null)
            return;
        photoOrientation = (sensorOrientation - display.getRotation() * 90 + 360) % 360;
        photoDeadline = SystemClock.elapsedRealtime() + MAX_SHARP_DELAY;
        setScanning(true);
    }

    private void capturePhoto(CameraCaptureSession session) {
        var reader = imageReader;
        if (reader == null)
            return;
        try {
            var request = session.getDevice().createCaptureRequest(CameraDevice.TEMPLATE_STILL_CAPTURE);
            request.addTarget(reader.getSurface());
            setCaptureOptions(request);
            request.set(CaptureRequest.JPEG_ORIENTATION, photoOrientation);
            request.set(CaptureRequest.JPEG_QUALITY, (byte)95);
            session.capture(request.build(), new CameraCaptureSession.CaptureCallback() {
                @Override
                public void onCaptureFailed(
                    CameraCaptureSession session, CaptureRequest request, CaptureFailure failure) {
                    onPhotoFailed();
                }
            }, cameraHandler);
        } catch (CameraAccessException | IllegalStateException | IllegalArgumentException exception) {
            Log.e(TAG, "Can't take photo", exception);
            onPhotoFailed();
        }
    }

    private void onPhotoFailed() {
        runOnUiThread(() -> setScanning(false));
        showMessage(R.string.scan_camera_error_message);
    }

    private void onImageAvailable(ImageReader reader) {
        byte[] jpeg;
        try (var image = reader.acquireLatestImage()) {
            if (image == null)
                return;
            var buffer = image.getPlanes()[0].getBuffer();
            jpeg = new byte[buffer.remaining()];
            buffer.get(jpeg);
        } catch (IllegalStateException exception) {
            Log.e(TAG, "Can't read photo", exception);
            onPhotoFailed();
            return;
        }
        runOnUiThread(() -> readPhoto(jpeg));
    }

    private void readPhoto(byte[] jpeg) {
        // The user went back or to another app just before the photo was there
        if (!scanning.get() || isFinishing() || isDestroyed())
            return;
        // This also turns off the flashlight and keeps the last frame on the screen
        closeCamera();
        var id = ++lastScanId;
        var dialog = new AlertDialog.Builder(this)
                         .setTitle(R.string.scan_reading_title)
                         .setView(R.layout.dialog_reading)
                         .setNegativeButton(R.string.dialog_cancel_button, (which, button) -> which.cancel())
                         .setOnCancelListener(which -> {
                             Native.cancelScan(id);
                             stopReading();
                         })
                         .create();
        dialog.setCanceledOnTouchOutside(false);
        dialog.show();
        readingDialog = dialog;
        executor.execute(() -> scan(id, jpeg));
    }

    // Go back to the camera
    private void stopReading() {
        readingDialog = null;
        setScanning(false);
        openCamera();
    }

    private void scan(int id, byte[] jpeg) {
        var scan = new Scan(List.of(), List.of());
        try {
            scan = Scanner.scan(getApplicationContext(), id, jpeg);
        } catch (IOException | RuntimeException | OutOfMemoryError exception) {
            Log.e(TAG, "Can't scan photo", exception);
        }
        var found = scan;
        runOnUiThread(() -> onScanned(id, found));
    }

    private void onScanned(int id, Scan scan) {
        // The user went back while the photo was read
        if (readingDialog == null || id != lastScanId)
            return;
        readingDialog.dismiss();
        readingDialog = null;
        if (scan.points().isEmpty()) {
            stopReading();
            showMessage(R.string.scan_empty_message);
            return;
        }
        var sheet = Sheets.get(this).get(getIntent().getLongExtra(EXTRA_SHEET_ID, 0));
        var isNew = sheet == null;
        if (sheet == null) {
            var now = System.currentTimeMillis();
            sheet = new Sheet(0, Sheet.formatDate(now), now, List.of(), null, "");
        }
        Native.addScan(sheet, scan);
        Sheets.get(this).save(sheet);
        if (isNew)
            SheetActivity.open(this, sheet.id);
        finish();
    }

    private void setScanning(boolean scanning) {
        if (!scanning)
            photoDeadline = 0;
        this.scanning.set(scanning);
    }

    private void showMessage(int messageId) {
        runOnUiThread(() -> {
            View container = findViewById(R.id.scan_container);
            Snackbar.make(container, messageId, Snackbar.LENGTH_LONG)
                .setAnchorView(findViewById(R.id.scan_photo_button))
                .show();
        });
    }
}
