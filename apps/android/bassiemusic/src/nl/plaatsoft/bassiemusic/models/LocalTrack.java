/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic.models;

/** A track on the device, with the identity and path to find the same track on the server */
public record LocalTrack(Track track, String identity, String relativePath) {}
