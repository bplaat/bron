/*
 * Copyright (c) 2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.nos.android.activities;

import java.util.Objects;

import android.os.Bundle;
import android.view.ViewGroup;

import nl.plaatsoft.android.fetch.FetchImageTask;
import nl.plaatsoft.android.material.EdgeToEdgeUtils;
import nl.plaatsoft.nos.android.R;

import org.jspecify.annotations.Nullable;

public class ImageActivity extends BaseActivity {
    @Override
    protected boolean forceDarkMode() {
        return true;
    }

    @Override
    public void onCreate(@Nullable Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_image);
        EdgeToEdgeUtils.applyWindowInsets(getWindow(), new @Nullable ViewGroup[] {null});

        findViewById(R.id.image_back_button).setOnClickListener(view -> { finish(); });

        FetchImageTask.with(this)
            .load(Objects.requireNonNull(getIntent().getStringExtra("url")))
            .into(findViewById(R.id.image_image))
            .fetch();
    }
}
