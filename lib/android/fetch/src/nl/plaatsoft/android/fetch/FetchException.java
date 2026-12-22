/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.android.fetch;

import java.io.IOException;

// A response with a status code that isn't successful (2xx)
public class FetchException extends IOException {
    private static final long serialVersionUID = 1L;

    private final int status;
    private final byte[] body;

    public FetchException(int status, byte[] body) {
        super("HTTP status " + status);
        this.status = status;
        this.body = body;
    }

    public int getStatus() {
        return status;
    }

    public byte[] getBody() {
        return body;
    }
}
