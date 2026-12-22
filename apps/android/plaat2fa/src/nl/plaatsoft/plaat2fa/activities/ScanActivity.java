/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.plaat2fa.activities;

import java.util.Arrays;
import java.util.Comparator;
import java.util.List;

import android.Manifest;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.graphics.ImageFormat;
import android.graphics.Matrix;
import android.graphics.RectF;
import android.graphics.SurfaceTexture;
import android.hardware.camera2.CameraAccessException;
import android.hardware.camera2.CameraCaptureSession;
import android.hardware.camera2.CameraCharacteristics;
import android.hardware.camera2.CameraDevice;
import android.hardware.camera2.CameraManager;
import android.hardware.camera2.CaptureRequest;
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

import nl.plaatsoft.android.material.EdgeToEdgeUtils;
import nl.plaatsoft.android.material.Snackbar;
import nl.plaatsoft.plaat2fa.Native;
import nl.plaatsoft.plaat2fa.R;

import org.jspecify.annotations.Nullable;

/// Scans a QR code with the camera, decoded by the Rust code, returns its content as result
public class ScanActivity extends BaseActivity implements TextureView.SurfaceTextureListener {
    public static final String EXTRA_CONTENT = "content";

    private static final String TAG = "ScanActivity";
    // Frames for decoding are about this size, enough for dense export QR codes
    private static final int ANALYSIS_WIDTH = 1280;
    private static final int ANALYSIS_HEIGHT = 720;
    private static final int MAX_PREVIEW_WIDTH = 1920;
    private static final long INVALID_MESSAGE_INTERVAL = 3000;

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
    private @Nullable ImageReader imageReader;
    private @Nullable Size previewSize;
    private boolean permissionRequested = false;
    private volatile boolean scanned = false;
    private long invalidMessageTime = 0;

    @Override
    public void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_scan);
        EdgeToEdgeUtils.applyWindowInsets(getWindow());
        findViewById(R.id.scan_back_button).setOnClickListener(view -> finish());
        preview = findViewById(R.id.scan_preview);
        preview.setSurfaceTextureListener(this);
    }

    @Override
    public void onResume() {
        super.onResume();
        var thread = new HandlerThread("Camera");
        thread.start();
        cameraThread = thread;
        cameraHandler = new Handler(thread.getLooper());
        if (preview.isAvailable())
            openCamera();
    }

    @Override
    public void onPause() {
        super.onPause();
        closeCamera();
        if (cameraThread != null)
            cameraThread.quitSafely();
        cameraThread = null;
        cameraHandler = null;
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
        if (camera != null || handler == null || !preview.isAvailable())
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
            var map =
                manager.getCameraCharacteristics(cameraId).get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP);
            if (map == null)
                throw new CameraAccessException(CameraAccessException.CAMERA_ERROR);
            var analysisSize =
                closestSize(map.getOutputSizes(ImageFormat.YUV_420_888), ANALYSIS_WIDTH, ANALYSIS_HEIGHT);
            var analysisAspect = (float)analysisSize.getWidth() / analysisSize.getHeight();
            previewSize =
                Arrays.stream(map.getOutputSizes(SurfaceTexture.class))
                    .filter(size -> size.getWidth() <= MAX_PREVIEW_WIDTH)
                    .min(Comparator
                            .comparingDouble(
                                (Size size) -> Math.abs((float)size.getWidth() / size.getHeight() - analysisAspect))
                            .thenComparingInt(size -> - size.getWidth() * size.getHeight()))
                    .orElse(analysisSize);
            runOnUiThread(this::updatePreviewTransform);

            var reader =
                ImageReader.newInstance(analysisSize.getWidth(), analysisSize.getHeight(), ImageFormat.YUV_420_888, 2);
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
                    device.close();
                    camera = null;
                }

                @Override
                public void onError(CameraDevice device, int error) {
                    device.close();
                    camera = null;
                    showMessage(R.string.scan_camera_error_message);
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
        try {
            var request = device.createCaptureRequest(CameraDevice.TEMPLATE_PREVIEW);
            request.addTarget(previewSurface);
            request.addTarget(reader.getSurface());
            request.set(CaptureRequest.CONTROL_AF_MODE, CaptureRequest.CONTROL_AF_MODE_CONTINUOUS_PICTURE);
            device.createCaptureSession(
                List.of(previewSurface, reader.getSurface()), new CameraCaptureSession.StateCallback() {
                    @Override
                    public void onConfigured(CameraCaptureSession session) {
                        try {
                            session.setRepeatingRequest(request.build(), null, handler);
                        } catch (CameraAccessException | IllegalStateException exception) {
                            Log.e(TAG, "Can't start preview", exception);
                        }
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

    private void closeCamera() {
        if (camera != null)
            camera.close();
        camera = null;
        if (imageReader != null)
            imageReader.close();
        imageReader = null;
    }

    // Decode the brightness plane of the newest frame on the camera thread
    private void onImageAvailable(ImageReader reader) {
        try (var image = reader.acquireLatestImage()) {
            if (image == null || scanned)
                return;
            var plane = image.getPlanes()[0];
            var buffer = plane.getBuffer();
            var luma = new byte[buffer.remaining()];
            buffer.get(luma);
            var content = Native.decodeQr(luma, image.getWidth(), image.getHeight(), plane.getRowStride());
            if (content == null)
                return;
            if (!isAccountContent(content)) {
                var now = SystemClock.elapsedRealtime();
                if (now - invalidMessageTime > INVALID_MESSAGE_INTERVAL) {
                    invalidMessageTime = now;
                    showMessage(R.string.scan_invalid_message);
                }
                return;
            }
            scanned = true;
            runOnUiThread(() -> {
                setResult(RESULT_OK, new Intent().putExtra(EXTRA_CONTENT, content));
                finish();
            });
        } catch (IllegalStateException exception) {
            Log.w(TAG, "Can't read camera frame", exception);
        }
    }

    private static boolean isAccountContent(String content) {
        try {
            Native.parseImport(content);
            return true;
        } catch (RuntimeException exception) {
            return false;
        }
    }

    private static Size closestSize(Size[] sizes, int width, int height) {
        return Arrays.stream(sizes)
            .min(Comparator.comparingInt(size -> Math.abs(size.getWidth() * size.getHeight() - width * height)))
            .orElse(new Size(width, height));
    }

    private void showMessage(int messageId) {
        runOnUiThread(() -> {
            View container = findViewById(R.id.scan_container);
            Snackbar.make(container, messageId, Snackbar.LENGTH_LONG).show();
        });
    }
}
