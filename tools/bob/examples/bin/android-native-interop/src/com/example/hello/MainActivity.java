package com.example.hello;

import android.app.Activity;
import android.os.Bundle;
import android.widget.TextView;

import com.example.calculator.Calculator;
import com.example.device.Device;

import org.jspecify.annotations.NullMarked;
import org.jspecify.annotations.Nullable;

@NullMarked
public final class MainActivity extends Activity {
    @Override
    protected void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        var text = "Add " + Native.add(3, 4) + " from Rust, multiply " + Native.multiply(3, 4) + " from C, subtract "
            + Calculator.subtract(7, 4) + " and API level " + Device.apiLevel() + " from libraries";
        var view = new TextView(this);
        view.setFitsSystemWindows(true);
        view.setText(text);
        setContentView(view);
    }
}
