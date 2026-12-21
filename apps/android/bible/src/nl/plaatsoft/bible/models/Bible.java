/*
 * Copyright (c) 2024-2025 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bible.models;

import java.util.ArrayList;

import org.jspecify.annotations.Nullable;

public record Bible(String path, String name, @Nullable String abbreviation, String language,
    @Nullable String copyright, @Nullable String releasedAt, String scrapedAt, ArrayList<Testament> testaments) {}
