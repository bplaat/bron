/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.plaatsoft.bassiemusic;

import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.security.GeneralSecurityException;
import java.security.KeyStore;
import java.util.Arrays;
import java.util.Map;
import javax.crypto.Cipher;
import javax.crypto.KeyGenerator;
import javax.crypto.SecretKey;
import javax.crypto.spec.GCMParameterSpec;

import android.content.Context;
import android.net.Uri;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;
import android.util.AtomicFile;
import android.util.Log;

import org.json.JSONException;
import org.json.JSONObject;
import org.jspecify.annotations.Nullable;

/**
 * The login at the server, in a file that is not backed up and encrypted with a key of the Android Keystore that never
 * leaves the device
 */
public final class Session {
    /** An expired login has to log in again, but its music stays until the user logs out */
    public record Login(String serverUrl, String userId, String token, boolean isExpired) {}

    private static final String TAG = "Session";
    private static final String KEY_ALIAS = "session";
    private static final String TRANSFORMATION = "AES/GCM/NoPadding";
    private static final int IV_LENGTH = 12;
    private static final int TAG_LENGTH = 128;

    private static @Nullable Session instance;

    private final AtomicFile file;
    private volatile @Nullable Login login;

    private Session(File file) {
        this.file = new AtomicFile(file);
        if (file.exists())
            load();
    }

    public static synchronized Session getInstance(Context context) {
        if (instance == null)
            instance = new Session(new File(context.getNoBackupFilesDir(), "session.bin"));
        return instance;
    }

    public @Nullable Login getLogin() {
        return login;
    }

    public void setLogin(@Nullable Login login) {
        this.login = login;
        if (login != null)
            save(login);
        else
            file.delete();
    }

    /** The headers to load something with, the token is only sent to the server that it is from */
    public Map<String, String> getHeaders(Uri uri) {
        var login = this.login;
        if (login == null)
            return Map.of();
        var serverUri = Uri.parse(login.serverUrl());
        var isServer = serverUri.getScheme() != null && serverUri.getScheme().equals(uri.getScheme())
            && serverUri.getHost() != null && serverUri.getHost().equals(uri.getHost())
            && serverUri.getPort() == uri.getPort();
        return isServer ? Map.of("Authorization", "Bearer " + login.token()) : Map.of();
    }

    // MARK: Storage
    private void load() {
        try {
            var data = file.readFully();
            var cipher = Cipher.getInstance(TRANSFORMATION);
            cipher.init(
                Cipher.DECRYPT_MODE, getKey(), new GCMParameterSpec(TAG_LENGTH, Arrays.copyOf(data, IV_LENGTH)));
            var json = new JSONObject(
                new String(cipher.doFinal(data, IV_LENGTH, data.length - IV_LENGTH), StandardCharsets.UTF_8));
            login = new Login(json.getString("serverUrl"), json.getString("userId"), json.getString("token"),
                json.getBoolean("isExpired"));
        } catch (IOException | GeneralSecurityException | JSONException exception) {
            Log.e(TAG, "Can't load session", exception);
        }
    }

    private void save(Login login) {
        FileOutputStream output = null;
        try {
            var json = new JSONObject()
                           .put("serverUrl", login.serverUrl())
                           .put("userId", login.userId())
                           .put("token", login.token())
                           .put("isExpired", login.isExpired());
            var cipher = Cipher.getInstance(TRANSFORMATION);
            cipher.init(Cipher.ENCRYPT_MODE, getKey());
            var encrypted = cipher.doFinal(json.toString().getBytes(StandardCharsets.UTF_8));
            output = file.startWrite();
            output.write(cipher.getIV());
            output.write(encrypted);
            file.finishWrite(output);
        } catch (IOException | GeneralSecurityException | JSONException exception) {
            Log.e(TAG, "Can't save session", exception);
            if (output != null)
                file.failWrite(output);
        }
    }

    private static SecretKey getKey() throws GeneralSecurityException, IOException {
        var keyStore = KeyStore.getInstance("AndroidKeyStore");
        keyStore.load(null);
        if (keyStore.getKey(KEY_ALIAS, null) instanceof SecretKey key)
            return key;
        var generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore");
        generator.init(
            new KeyGenParameterSpec.Builder(KEY_ALIAS, KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build());
        return generator.generateKey();
    }
}
