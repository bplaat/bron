/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.models;

import android.net.Uri;

/**
 * A music file that this app downloaded, with its path on the storage volume and the time in seconds that it was saved
 */
public record Download(String trackId, Uri uri, String path, long size, long modifiedAt) {}
