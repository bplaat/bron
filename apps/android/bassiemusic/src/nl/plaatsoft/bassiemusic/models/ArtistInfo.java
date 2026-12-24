/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.models;

import android.net.Uri;

import org.jspecify.annotations.Nullable;

/** The tags of an artist. The local ID is made of its name, an artist on the server has another ID. */
public record ArtistInfo(String id, String localId, String name, @Nullable Uri coverUri) {
    public static String localId(String name) {
        return Track.LOCAL_PREFIX + Identity.of(name);
    }

    public static ArtistInfo ofLocal(String name) {
        return ofLocal(name, name);
    }

    /** The shown name can be translated, the other one is the name on every device */
    public static ArtistInfo ofLocal(String name, String identityName) {
        return new ArtistInfo(localId(identityName), localId(identityName), name, null);
    }
}
