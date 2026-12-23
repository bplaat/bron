/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.hikeandseek;

import android.hardware.Sensor;
import android.hardware.SensorEvent;
import android.hardware.SensorEventListener;
import android.hardware.SensorManager;
import android.hardware.camera2.CaptureResult;
import android.os.Handler;
import android.os.SystemClock;

/// Tells if a photo will be good enough to read, from the preview frames and how fast the phone turns
public final class PhotoGuide implements SensorEventListener {
    public enum State { READY, DARK, UNFOCUSED, MOVING }

    // The exposure time in seconds times the ISO, this is a dim room of about 30 lux
    private static final float MAX_EXPOSURE = 30;
    // How far the phone can turn during the exposure in radians, about 6 pixels of the photo
    private static final float MAX_TURN = 0.002f;
    // Don't show every small change
    private static final long STATE_DELAY = 400;

    private float speed = 0;
    private boolean isSharp = false;
    private State state = State.READY;
    private State nextState = State.READY;
    private long nextStateAt = 0;

    /// Start to follow the phone, use this object only on the thread of the handler
    public void start(SensorManager manager, Handler handler) {
        var gyroscope = manager.getDefaultSensor(Sensor.TYPE_GYROSCOPE);
        if (gyroscope != null)
            manager.registerListener(this, gyroscope, SensorManager.SENSOR_DELAY_GAME, handler);
    }

    public void stop(SensorManager manager) {
        manager.unregisterListener(this);
    }

    @Override
    public void onSensorChanged(SensorEvent event) {
        var turn = (float)Math.hypot(Math.hypot(event.values[0], event.values[1]), event.values[2]);
        speed = Math.max(turn, speed * 0.8f);
    }

    @Override
    public void onAccuracyChanged(Sensor sensor, int accuracy) {}

    public void update(CaptureResult frame) {
        // Not every camera reports these
        var exposureTime = frame.get(CaptureResult.SENSOR_EXPOSURE_TIME);
        var iso = frame.get(CaptureResult.SENSOR_SENSITIVITY);
        var focus = frame.get(CaptureResult.CONTROL_AF_STATE);
        var exposure = frame.get(CaptureResult.CONTROL_AE_STATE);
        var seconds = exposureTime != null ? exposureTime / 1e9f : 0;

        var isDark = (exposure != null && exposure == CaptureResult.CONTROL_AE_STATE_FLASH_REQUIRED)
            || (iso != null && seconds * iso > MAX_EXPOSURE);
        var isFocused = focus == null
            || (focus != CaptureResult.CONTROL_AF_STATE_PASSIVE_SCAN
                && focus != CaptureResult.CONTROL_AF_STATE_PASSIVE_UNFOCUSED);
        var isMoving = speed * seconds > MAX_TURN;
        isSharp = isFocused && !isMoving;

        var newState = isDark ? State.DARK : !isFocused ? State.UNFOCUSED : isMoving ? State.MOVING : State.READY;
        var now = SystemClock.elapsedRealtime();
        if (newState != nextState) {
            nextState = newState;
            nextStateAt = now;
        } else if (now - nextStateAt >= STATE_DELAY)
            state = newState;
    }

    /// If the last frame was in focus and the phone was still
    public boolean isSharp() {
        return isSharp;
    }

    public State getState() {
        return state;
    }
}
