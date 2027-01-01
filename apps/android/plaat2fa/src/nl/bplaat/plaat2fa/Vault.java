/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

package nl.bplaat.plaat2fa;

import static nl.plaatsoft.android.signals.Signals.signal;

import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.security.GeneralSecurityException;
import java.security.KeyStore;
import java.time.Instant;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Comparator;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.Set;
import javax.crypto.Cipher;
import javax.crypto.KeyGenerator;
import javax.crypto.SecretKey;
import javax.crypto.spec.GCMParameterSpec;

import android.content.Context;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;
import android.util.AtomicFile;
import android.util.Log;

import nl.bplaat.plaat2fa.models.Account;
import nl.bplaat.plaat2fa.models.Group;
import nl.plaatsoft.android.signals.Signal;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;
import org.jspecify.annotations.Nullable;

/// All groups and accounts of the app and the sync connection, saved in a file that is encrypted with a key of the
/// Android Keystore that never leaves the device
public final class Vault {
    private static final String TAG = "Vault";
    private static final String KEY_ALIAS = "vault";
    private static final String TRANSFORMATION = "AES/GCM/NoPadding";
    private static final int IV_LENGTH = 12;
    private static final int TAG_LENGTH = 128;
    /// The most items of each list the sync endpoint takes, more changes are sent by the next sync
    private static final int MAX_SYNC_ITEMS = 1000;
    private static final Comparator<Group> GROUP_ORDER =
        Comparator.<Group>comparingInt(group -> group.position).thenComparing(group -> group.createdAt);
    private static final Comparator<Account> ACCOUNT_ORDER =
        Comparator.<Account>comparingInt(account -> account.position).thenComparing(account -> account.createdAt);

    private static @Nullable Vault instance;

    public static synchronized Vault get(Context context) {
        if (instance == null)
            instance = new Vault(new File(context.getFilesDir(), "vault.bin"));
        return instance;
    }

    private final AtomicFile file;
    private final Signal<Integer> version = signal(0);
    private List<Group> groups = new ArrayList<>();
    private List<Account> accounts = new ArrayList<>();
    // Deletions that are not synced yet: id to deletion time
    private Map<String, String> deletions = new HashMap<>();
    private @Nullable String serverUrl;
    private @Nullable String token;
    private @Nullable String userId;
    private @Nullable String syncedAt;

    private Vault(File file) {
        this.file = new AtomicFile(file);
        if (file.exists())
            load();
    }

    // MARK: Changes
    /// Changes when the vault is saved, read it in an effect or computed to rerun it then
    public int version() {
        return version.get();
    }

    // MARK: Groups
    public List<Group> getGroups() {
        return groups.stream().sorted(GROUP_ORDER).toList();
    }

    public @Nullable Group findGroup(@Nullable String id) {
        return groups.stream().filter(group -> group.id.equals(id)).findFirst().orElse(null);
    }

    public void saveGroup(Group group) {
        if (findGroup(group.id) == null)
            group.position = groups.stream().mapToInt(other -> other.position + 1).max().orElse(0);
        groups.removeIf(other -> other.id.equals(group.id));
        groups.add(touch(group));
        save();
    }

    public void deleteGroup(Group group) {
        groups.removeIf(other -> other.id.equals(group.id));
        // Like the server the accounts of the group move to no group without a change
        for (var account : accounts) {
            if (group.id.equals(account.groupId))
                account.groupId = null;
        }
        deletions.put(group.id, Instant.now().toString());
        save();
    }

    public void moveGroup(Group group, int delta) {
        groups = move(getGroups(), group.id, delta, item -> item.id, (item, position) -> {
            if (item.position != position) {
                item.position = position;
                touch(item);
            }
        });
        save();
    }

    // MARK: Accounts
    public List<Account> getAccounts() {
        return accounts.stream().sorted(ACCOUNT_ORDER).toList();
    }

    public @Nullable Account findAccount(String id) {
        return accounts.stream().filter(account -> account.id.equals(id)).findFirst().orElse(null);
    }

    public void saveAccount(Account account) {
        accounts.removeIf(other -> other.id.equals(account.id));
        accounts.add(touch(account));
        save();
    }

    /// Add accounts after the existing accounts
    public void addAccounts(List<Account> newAccounts) {
        var position = accounts.stream().mapToInt(account -> account.position + 1).max().orElse(0);
        for (var account : newAccounts) {
            account.position = position++;
            accounts.add(touch(account));
        }
        save();
    }

    public void deleteAccount(Account account) {
        accounts.removeIf(other -> other.id.equals(account.id));
        deletions.put(account.id, Instant.now().toString());
        save();
    }

    public void moveAccount(Account account, int delta) {
        accounts = move(getAccounts(), account.id, delta, item -> item.id, (item, position) -> {
            if (item.position != position) {
                item.position = position;
                touch(item);
            }
        });
        save();
    }

    public boolean hasSecret(String secret) {
        return accounts.stream().anyMatch(account -> account.secret.equals(secret));
    }

    // MARK: Sync connection
    public boolean isConnected() {
        return token != null;
    }

    public @Nullable String getServerUrl() {
        return serverUrl;
    }

    public @Nullable String getToken() {
        return token;
    }

    public @Nullable String getUserId() {
        return userId;
    }

    public @Nullable String getSyncedAt() {
        return syncedAt;
    }

    /// Connect to a server, the first sync sends everything. Deletions that are not synced yet are only kept when
    /// logging in again to the same account
    public void connect(String serverUrl, String token, String userId) {
        if (!serverUrl.equals(this.serverUrl) || !userId.equals(this.userId))
            deletions.clear();
        this.serverUrl = serverUrl;
        this.token = token;
        this.userId = userId;
        syncedAt = null;
        groups.forEach(group -> group.dirty = true);
        accounts.forEach(account -> account.dirty = true);
        save();
    }

    /// The server and user are kept to recognize them at the next login
    public void disconnect() {
        token = null;
        syncedAt = null;
        save();
    }

    // MARK: Sync
    /// The changes since the last sync for the sync endpoint
    public JSONObject createSyncBody() throws JSONException {
        var jsonGroups = new JSONArray();
        for (var group : groups) {
            if (group.dirty && jsonGroups.length() < MAX_SYNC_ITEMS)
                jsonGroups.put(group.toJSON());
        }
        var jsonAccounts = new JSONArray();
        for (var account : accounts) {
            if (account.dirty && jsonAccounts.length() < MAX_SYNC_ITEMS)
                jsonAccounts.put(account.toJSON());
        }
        var jsonDeletions = new JSONArray();
        for (var deletion : deletions.entrySet()) {
            if (jsonDeletions.length() < MAX_SYNC_ITEMS)
                jsonDeletions.put(new JSONObject().put("id", deletion.getKey()).put("deletedAt", deletion.getValue()));
        }
        return new JSONObject()
            .putOpt("since", syncedAt)
            .put("groups", jsonGroups)
            .put("accounts", jsonAccounts)
            .put("deletions", jsonDeletions);
    }

    /// Whether a sync body is full, so more changes may wait for the next sync
    public static boolean isFullSyncBody(JSONObject body) throws JSONException {
        for (var key : new String[] {"groups", "accounts", "deletions"}) {
            if (body.getJSONArray(key).length() >= MAX_SYNC_ITEMS)
                return true;
        }
        return false;
    }

    /// Merge the response of the server, records that changed during the request stay to be sent the next time
    public void applySync(JSONObject body, JSONObject response) throws JSONException {
        var sentUpdatedAt = new HashMap<String, String>();
        for (var key : new String[] {"groups", "accounts"}) {
            var items = body.getJSONArray(key);
            for (var i = 0; i < items.length(); i++) {
                var item = items.getJSONObject(i);
                sentUpdatedAt.put(item.getString("id"), item.getString("updatedAt"));
            }
        }
        var sentDeletions = body.getJSONArray("deletions");
        for (var i = 0; i < sentDeletions.length(); i++)
            deletions.remove(sentDeletions.getJSONObject(i).getString("id"));

        var serverGroups = response.getJSONArray("groups");
        for (var i = 0; i < serverGroups.length(); i++) {
            var group = Group.fromJSON(serverGroups.getJSONObject(i));
            var local = findGroup(group.id);
            if (isNewerThanServer(
                    local != null && local.dirty, local != null ? local.updatedAt : null, group.id, sentUpdatedAt))
                continue;
            groups.removeIf(other -> other.id.equals(group.id));
            groups.add(group);
        }
        var serverAccounts = response.getJSONArray("accounts");
        for (var i = 0; i < serverAccounts.length(); i++) {
            var account = Account.fromJSON(serverAccounts.getJSONObject(i));
            var local = findAccount(account.id);
            if (isNewerThanServer(
                    local != null && local.dirty, local != null ? local.updatedAt : null, account.id, sentUpdatedAt))
                continue;
            accounts.removeIf(other -> other.id.equals(account.id));
            accounts.add(account);
        }

        var serverDeletions = response.getJSONArray("deletions");
        Set<String> deletedIds = new HashSet<>();
        for (var i = 0; i < serverDeletions.length(); i++)
            deletedIds.add(serverDeletions.getJSONObject(i).getString("id"));
        groups.removeIf(group
            -> deletedIds.contains(group.id)
                && !isNewerThanServer(group.dirty, group.updatedAt, group.id, sentUpdatedAt));
        accounts.removeIf(account
            -> deletedIds.contains(account.id)
                && !isNewerThanServer(account.dirty, account.updatedAt, account.id, sentUpdatedAt));
        for (var account : accounts) {
            if (account.groupId != null && findGroup(account.groupId) == null)
                account.groupId = null;
        }

        // The server returns every change it took, so sent records that are still unchanged were refused and
        // aren't sent again
        for (var group : groups) {
            if (group.dirty && Objects.equals(sentUpdatedAt.get(group.id), group.updatedAt))
                group.dirty = false;
        }
        for (var account : accounts) {
            if (account.dirty && Objects.equals(sentUpdatedAt.get(account.id), account.updatedAt))
                account.dirty = false;
        }

        syncedAt = response.getString("syncedAt");
        save();
    }

    // A local record that is changed and not sent or changed after it was sent is newer than the server
    private static boolean isNewerThanServer(
        boolean dirty, @Nullable String updatedAt, String id, Map<String, String> sentUpdatedAt) {
        return dirty && !Objects.equals(sentUpdatedAt.get(id), updatedAt);
    }

    // MARK: Utils
    private static Group touch(Group group) {
        group.updatedAt = Instant.now().toString();
        group.dirty = true;
        return group;
    }

    private static Account touch(Account account) {
        account.updatedAt = Instant.now().toString();
        account.dirty = true;
        return account;
    }

    private interface IdGetter<T> {
        String getId(T item);
    }

    private interface PositionSetter<T> {
        void setPosition(T item, int position);
    }

    // Move an item in an ordered list and number the positions again
    private static <T> List<T> move(
        List<T> items, String id, int delta, IdGetter<T> idGetter, PositionSetter<T> positionSetter) {
        var list = new ArrayList<>(items);
        for (var index = 0; index < list.size(); index++) {
            if (idGetter.getId(list.get(index)).equals(id)) {
                var newIndex = Math.max(0, Math.min(list.size() - 1, index + delta));
                list.add(newIndex, list.remove(index));
                break;
            }
        }
        for (var position = 0; position < list.size(); position++)
            positionSetter.setPosition(list.get(position), position);
        return list;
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

            var jsonGroups = json.getJSONArray("groups");
            for (var i = 0; i < jsonGroups.length(); i++)
                groups.add(Group.fromJSON(jsonGroups.getJSONObject(i)));
            var jsonAccounts = json.getJSONArray("accounts");
            for (var i = 0; i < jsonAccounts.length(); i++)
                accounts.add(Account.fromJSON(jsonAccounts.getJSONObject(i)));
            var jsonDeletions = json.getJSONObject("deletions");
            for (var iterator = jsonDeletions.keys(); iterator.hasNext();) {
                var id = iterator.next();
                deletions.put(id, jsonDeletions.getString(id));
            }
            serverUrl = json.isNull("serverUrl") ? null : json.getString("serverUrl");
            token = json.isNull("token") ? null : json.getString("token");
            userId = json.isNull("userId") ? null : json.getString("userId");
            syncedAt = json.isNull("syncedAt") ? null : json.getString("syncedAt");
        } catch (IOException | GeneralSecurityException | JSONException exception) {
            // Keep the unreadable file instead of overwriting it with an empty vault on the next save
            // JSON errors contain the parsed text, which can hold secrets, so they are logged without it
            Log.e(TAG, "Can't load vault", exception instanceof JSONException ? null : exception);
            groups.clear();
            accounts.clear();
            deletions.clear();
            var baseFile = file.getBaseFile();
            if (!baseFile.renameTo(new File(baseFile.getPath() + ".broken")))
                Log.e(TAG, "Can't keep the unreadable vault");
        }
    }

    private void save() {
        FileOutputStream output = null;
        try {
            var jsonGroups = new JSONArray();
            for (var group : groups)
                jsonGroups.put(group.toJSON().put("dirty", group.dirty));
            var jsonAccounts = new JSONArray();
            for (var account : accounts)
                jsonAccounts.put(account.toJSON().put("dirty", account.dirty));
            var json = new JSONObject()
                           .put("groups", jsonGroups)
                           .put("accounts", jsonAccounts)
                           .put("deletions", new JSONObject(deletions))
                           .putOpt("serverUrl", serverUrl)
                           .putOpt("token", token)
                           .putOpt("userId", userId)
                           .putOpt("syncedAt", syncedAt);

            var cipher = Cipher.getInstance(TRANSFORMATION);
            cipher.init(Cipher.ENCRYPT_MODE, getKey());
            var encrypted = cipher.doFinal(json.toString().getBytes(StandardCharsets.UTF_8));
            output = file.startWrite();
            output.write(cipher.getIV());
            output.write(encrypted);
            file.finishWrite(output);
        } catch (IOException | GeneralSecurityException | JSONException exception) {
            Log.e(TAG, "Can't save vault", exception);
            if (output != null)
                file.failWrite(output);
        }
        version.set(version.peek() + 1);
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
