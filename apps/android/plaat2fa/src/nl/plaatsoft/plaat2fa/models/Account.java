/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.plaat2fa.models;

import java.time.Instant;
import java.util.Locale;
import java.util.UUID;

import org.json.JSONException;
import org.json.JSONObject;
import org.jspecify.annotations.Nullable;

public class Account {
    public static final String TYPE_TOTP = "totp";
    public static final String TYPE_HOTP = "hotp";
    public static final String TYPE_STEAM = "steam";
    public static final int STEAM_DIGITS = 5;

    public String id = UUID.randomUUID().toString();
    public @Nullable String groupId = null;
    public String otpType = TYPE_TOTP;
    public String service = "";
    public String account = "";
    public String secret = "";
    public String algorithm = "sha1";
    public int digits = 6;
    public int period = 30;
    public long counter = 0;
    public @Nullable String icon = null;
    public int position = 0;
    public String createdAt = Instant.now().toString();
    public String updatedAt = createdAt;
    // Changed since the last sync
    public boolean dirty = true;

    public boolean isHotp() {
        return otpType.equals(TYPE_HOTP);
    }

    public boolean matches(String query) {
        var lowerQuery = query.toLowerCase(Locale.getDefault());
        return service.toLowerCase(Locale.getDefault()).contains(lowerQuery)
            || account.toLowerCase(Locale.getDefault()).contains(lowerQuery);
    }

    public Account copy() {
        try {
            return fromJSON(toJSON().put("dirty", dirty));
        } catch (JSONException exception) {
            throw new IllegalStateException(exception);
        }
    }

    public static Account fromJSON(JSONObject json) throws JSONException {
        var account = new Account();
        account.id = json.optString("id", account.id);
        account.groupId = json.isNull("groupId") ? null : json.getString("groupId");
        account.otpType = json.getString("otpType");
        account.service = json.getString("service");
        account.account = json.getString("account");
        account.secret = json.getString("secret");
        account.algorithm = json.getString("algorithm");
        account.digits = json.getInt("digits");
        account.period = json.getInt("period");
        account.counter = json.getLong("counter");
        account.icon = json.isNull("icon") ? null : json.getString("icon");
        account.position = json.optInt("position", 0);
        account.createdAt = json.optString("createdAt", account.createdAt);
        account.updatedAt = json.optString("updatedAt", account.updatedAt);
        account.dirty = json.optBoolean("dirty", false);
        return account;
    }

    public JSONObject toJSON() throws JSONException {
        return new JSONObject()
            .put("id", id)
            .putOpt("groupId", groupId)
            .put("otpType", otpType)
            .put("service", service)
            .put("account", account)
            .put("secret", secret)
            .put("algorithm", algorithm)
            .put("digits", digits)
            .put("period", period)
            .put("counter", counter)
            .putOpt("icon", icon)
            .put("position", position)
            .put("createdAt", createdAt)
            .put("updatedAt", updatedAt);
    }
}
