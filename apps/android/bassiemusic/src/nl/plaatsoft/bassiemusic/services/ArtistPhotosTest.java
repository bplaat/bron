/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.services;

import static org.junit.Assert.*;

import java.util.List;

import nl.plaatsoft.bassiemusic.services.ArtistPhotos.Image;

import org.junit.Test;

public class ArtistPhotosTest {
    private static final List<Image> IMAGES =
        List.of(new Image("small", 160), new Image("large", 640), new Image("huge", 1000));

    @Test
    public void testOnlyAnArtistWithTheSameNameIsUsed() {
        var names = List.of("Daft Punk Tribute", "daft punk");
        var image = ArtistPhotos.bestImage("Daft Punk", names, List.of(IMAGES, IMAGES));
        assertNotNull(image);
        assertEquals("large", image.url());
        assertNull(ArtistPhotos.bestImage("Daft Punk", List.of("Daft Punk Tribute"), List.of(IMAGES)));
        assertNull(ArtistPhotos.bestImage("Daft Punk", List.of("Daft Punk"), List.of(List.of())));
    }

    @Test
    public void testTheLargestImageIsUsedWhenAllAreSmall() {
        var images = List.of(new Image("small", 160), new Image("medium", 320));
        var image = ArtistPhotos.bestImage("Alpha", List.of("Alpha"), List.of(images));
        assertNotNull(image);
        assertEquals("medium", image.url());
    }
}
