/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.models;

import org.jspecify.annotations.Nullable;

/** A track on the server with its downloaded file, unavailable when the server lost its file */
public record ServerTrack(Track track, String identity, boolean isAvailable, String path, @Nullable Download download) {
}
