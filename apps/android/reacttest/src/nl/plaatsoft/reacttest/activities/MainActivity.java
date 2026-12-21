/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.reacttest.activities;

import android.app.Activity;
import android.content.Intent;
import android.os.Bundle;

import nl.plaatsoft.reacttest.components.HomeScreen;

import org.jspecify.annotations.Nullable;

public class MainActivity extends Activity {
    @Override
    public void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(new HomeScreen(this, () -> startActivity(new Intent(this, SettingsActivity.class))));
    }
}
