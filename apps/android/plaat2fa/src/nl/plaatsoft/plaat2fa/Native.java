/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.plaat2fa;

import nl.plaatsoft.plaat2fa.models.Account;

import org.jspecify.annotations.Nullable;

/// The Rust code of the app, shared with the Plaat2FA server, errors throw a RuntimeException
@SuppressWarnings("restricted")
public final class Native {
    static {
        System.loadLibrary("plaat2fa-native");
    }

    private Native() {}

    /// The code of an account at a Unix time, the counter is only used by HOTP accounts
    public static native String code(
        String otpType, String secret, String algorithm, int digits, int period, long counter, long unixSeconds);

    /// The code of a TOTP or Steam account at a Unix time or the code of the counter of a HOTP account
    public static String code(Account account, long unixSeconds) {
        return code(account.otpType, account.secret, account.algorithm, account.digits, account.period, account.counter,
            unixSeconds);
    }

    /// The secret in uppercase without spaces and padding, null when it is no valid Base32
    public static native @Nullable String normalizeSecret(String secret);

    /// Detect the format of a backup or otpauth links, returns the JSON of the format and accounts
    public static native String parseImport(String content);

    /// Export a JSON array of accounts with ids as 2FAuth JSON
    public static native String exportTwofauth(String accounts, String datetime);

    /// Export a JSON array of accounts as otpauth links
    public static native String exportOtpauth(String accounts);

    /// Decode the first QR code in a greyscale image, null when there is none
    public static native @Nullable String decodeQr(byte[] luma, int width, int height, int rowStride);
}
