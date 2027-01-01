/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { api, confirmAction, preferences, showMessage } from './ipc.js';
import { invalidateRawQuery } from './query.js';
import { emptyForeignKey, emptySchemaColumn, emptySchemaIndex } from './schema.js';
import { emptyFilter } from './tables.js';

// Connections to SQLite files and MySQL servers and their databases

export const supportsUnixSocket = !navigator.userAgent.includes('Windows');

export const connectionMembers = {
    async openDatabase(event) {
        if (this.sqlTransferRunning || this.schemaSaving) return;
        this.connectionError = '';
        this.openConnectionDialog(event && event.currentTarget);
    },

    openConnectionDialog(opener = document.activeElement) {
        this.openModal('connection', opener);
    },

    closeConnectionDialog() {
        if (this.activeModal === 'connection') this.closeModal();
    },

    connectionTitle() {
        if (!this.dbOpened) return 'Connect…';
        if (this.connectionKind === 'sqlite') return this.dbFileName;
        return this.currentDatabase || 'Select a database';
    },

    // Opens the connection dialog when nothing is open, otherwise the connection menu below the button
    toggleConnectionMenu(event) {
        if (!this.dbOpened) {
            this.openDatabase(event);
            return;
        }
        if (this.connectionMenu) {
            this.closeMenus();
            return;
        }
        const rect = event.currentTarget.getBoundingClientRect();
        this.closeMenus();
        this.connectionMenu = { x: rect.left, y: rect.bottom + 4 };
    },

    async chooseDatabase(database) {
        this.closeMenus();
        if (database !== this.currentDatabase) await this.selectDatabase(database);
    },

    hasDatabaseView() {
        return this.dbOpened && (this.connectionKind === 'sqlite' || this.currentDatabase !== '');
    },

    async openSqliteDatabase() {
        const { path } = await window.ipc.request({ type: 'openFileDialog' });
        if (!path) return;
        await this._openDatabaseByPath(path);
    },

    async _openDatabaseByPath(path) {
        const { ok, error } = await window.ipc.request({ type: 'openDatabase', path });
        if (!ok) {
            if (preferences.get('dbPath') === path) {
                preferences.remove('dbPath');
            }
            await showMessage('Failed to open database', error);
            return;
        }
        this.dbPath = path;
        this.dbFileName = path.replace(/.*[\\/]/, '');
        this.connectionKind = 'sqlite';
        this.connectionLabel = this.dbFileName;
        this.currentDatabase = this.dbFileName;
        this.activeDatabase = '';
        this.databases = [];
        preferences.set('dbPath', path);
        this.dbOpened = true;
        this.closeConnectionDialog();
        this.resetBrowser();
        document.title = `Sequel Explorer - ${this.dbFileName}`;
        await this.loadTables();
        const lastTable = preferences.get('tableName');
        if (lastTable && this.tables.includes(lastTable)) {
            await this.selectTable(lastTable);
        }
    },

    async restoreMysqlConnection() {
        const savedConnection = preferences.get('mysqlConnection');
        if (!savedConnection) return;
        try {
            const connection = JSON.parse(savedConnection);
            if (!connection || !connection.transport || !connection.user) return;
            this.mysql = { ...this.mysql, ...connection, password: '', remember: true };
            this.connectionTab = 'mysql';
            if (!(await this._openMysql(true))) this.openConnectionDialog();
        } catch (_error) {
            preferences.remove('mysqlConnection');
        }
    },

    async openMysql() {
        return this._openMysql(false);
    },

    async _openMysql(useSavedPassword) {
        if (this.isConnecting) return;
        this.isConnecting = true;
        this.connectionError = '';
        let response;
        try {
            let previousConnection = null;
            try {
                const savedConnection = JSON.parse(preferences.get('mysqlConnection'));
                if (savedConnection && savedConnection.transport && savedConnection.user) {
                    previousConnection = savedConnection;
                }
            } catch (_error) {
                preferences.remove('mysqlConnection');
            }
            response = await window.ipc.request({
                type: 'openMysql',
                ...this.mysql,
                password: useSavedPassword ? null : this.mysql.password,
                previousConnection,
            });
        } finally {
            this.isConnecting = false;
        }
        if (!response.ok) {
            this.connectionError = response.error || 'Failed to connect';
            return false;
        }

        this.mysql.password = '';
        if (this.mysql.remember && response.credentialSaved) {
            const { transport, host, port, socket, user, tls } = this.mysql;
            preferences.set('mysqlConnection', JSON.stringify({ transport, host, port, socket, user, tls }));
        } else {
            preferences.remove('mysqlConnection');
        }
        if (response.credentialError) {
            await showMessage(
                'Connected, but credentials could not be saved securely',
                response.credentialError,
                'warning',
            );
        }

        preferences.remove('dbPath');
        this.dbPath = '';
        this.dbFileName = this.mysql.transport === 'tcp' ? this.mysql.host : this.mysql.socket;
        this.connectionKind = 'mysql';
        this.connectionLabel =
            this.mysql.transport === 'tcp'
                ? `${this.mysql.user}@${this.mysql.host}:${this.mysql.port}`
                : `${this.mysql.user}@${this.mysql.socket}`;
        this.dbOpened = true;
        this.currentDatabase = '';
        this.activeDatabase = '';
        this.closeConnectionDialog();
        this.resetBrowser();
        document.title = `Sequel Explorer - ${this.connectionLabel}`;
        await this.loadDatabases();

        const lastDatabase = preferences.get('mysqlDatabase');
        const database = this.databases.includes(lastDatabase) ? lastDatabase : this.databases[0];
        if (database) await this.selectDatabase(database);
        return true;
    },

    async loadDatabases() {
        const generation = this.viewGeneration;
        try {
            const data = await api('/api/databases');
            if (generation !== this.viewGeneration) return;
            if (data.error) {
                this.browserError = data.error;
                this.databases = [];
                return;
            }
            this.browserError = '';
            this.databases = data;
        } catch (error) {
            if (generation !== this.viewGeneration) return;
            this.browserError = `Failed to load databases: ${error.message}`;
            this.databases = [];
        }
    },

    async selectDatabase(database) {
        if (!database || this.isSelectingDatabase || this.sqlTransferRunning || this.schemaSaving) return;
        this.isSelectingDatabase = true;
        let response;
        try {
            response = await window.ipc.request({ type: 'selectMysqlDatabase', database });
        } finally {
            this.isSelectingDatabase = false;
        }
        if (!response.ok) {
            this.currentDatabase = this.activeDatabase;
            await showMessage('Failed to open database', response.error);
            return;
        }
        this.currentDatabase = database;
        this.activeDatabase = database;
        this.dbFileName = database;
        preferences.set('mysqlDatabase', database);
        this.resetBrowser();
        document.title = `Sequel Explorer - ${this.connectionLabel} - ${database}`;
        await this.loadTables();
        const lastTable = preferences.get('tableName');
        if (lastTable && this.tables.includes(lastTable)) await this.selectTable(lastTable);
    },

    resetBrowser() {
        if (this.activeModal !== 'connection') this.closeModal();
        this.viewGeneration += 1;
        this.isLoading = false;
        this.isQueryRunning = false;
        this.tables = [];
        this.currentTable = null;
        this.currentOffset = 0;
        this.currentTotal = 0;
        this.currentCursor = null;
        this.columns = [];
        this.rows = [];
        this.rowCount = '';
        this.schemaSql = '';
        this.schemaTableName = '';
        this.schemaColumns = [];
        this.schemaIndexes = [];
        this.schemaError = '';
        this.schemaLoading = false;
        this.schemaSaving = false;
        this.newSchemaColumn = emptySchemaColumn();
        this.newSchemaIndex = emptySchemaIndex();
        this.queryText = '';
        this.isCustomQuery = false;
        this.activeTab = 'data';
        this.showDataTable = false;
        this.showDataLoading = false;
        this.showDataEmpty = false;
        this.browserError = '';
        this.rowActionError = '';
        invalidateRawQuery();
        this.rawQueryText = '';
        this.rawQueryColumns = [];
        this.rawQueryRows = [];
        this.rawQueryStatus = 'Ready';
        this.rawQueryError = '';
        this.rawQueryRunning = false;
        this.rawQueryHasRun = false;
        this.rowFields = [];
        this.rowDialogError = '';
        this.isSavingRow = false;
        this.rowMenu = null;
        this.tableMenu = null;
        this.isRowActionRunning = false;
        this.clearSelection();
        this.sortColumn = null;
        this.sortDesc = false;
        this.filter = null;
        this.filterDraft = emptyFilter();
        this.schemaForeignKeys = [];
        this.newForeignKey = emptyForeignKey();
        this.referencedColumns = [];
    },

    openCreateDatabaseDialog() {
        if (this.connectionKind !== 'mysql') return;
        this.openFormDialog({
            kind: 'createDatabase',
            title: 'New database',
            submitLabel: 'Create database',
            characterSet: 'utf8mb4',
        });
    },

    async dropCurrentDatabase() {
        this.closeMenus();
        const database = this.currentDatabase;
        if (this.connectionKind !== 'mysql' || !database) return;
        const confirmed = await confirmAction(
            `Delete database ${database}?`,
            'All tables and data in this database are removed. This cannot be undone.',
            'Delete database',
        );
        if (!confirmed) return;
        const data = await api('/api/databases', 'DELETE', { name: database });
        if (data.error) {
            await showMessage(`Could not delete ${database}`, data.error);
            return;
        }
        if (preferences.get('mysqlDatabase') === database) preferences.remove('mysqlDatabase');
        this.resetBrowser();
        this.currentDatabase = '';
        this.activeDatabase = '';
        await this.loadDatabases();
        if (this.databases.length > 0) await this.selectDatabase(this.databases[0]);
    },

    async importSql() {
        if (!this.dbOpened || this.sqlTransferRunning) return;
        if (this.connectionKind === 'mysql' && !this.currentDatabase) {
            await showMessage('No database selected', 'Select a MySQL database before importing SQL.', 'info');
            return;
        }
        const confirmed = await confirmAction(
            'Import a SQL file?',
            'The script runs against the current database and may modify or delete data.',
            'Choose file',
        );
        if (!confirmed) return;
        this.sqlTransferRunning = true;
        try {
            const { cancelled, error } = await window.ipc.request({ type: 'importSql' });
            if (cancelled) return;
            if (error) {
                this.resetBrowser();
                await this.loadTables();
                await showMessage('SQL import failed', error);
                return;
            }
            this.resetBrowser();
            await this.loadTables();
            await showMessage('SQL import completed', 'The SQL file was imported successfully.', 'info');
        } finally {
            this.sqlTransferRunning = false;
        }
    },

    async exportSql() {
        if (!this.dbOpened || this.sqlTransferRunning) return;
        if (this.connectionKind === 'mysql' && !this.currentDatabase) {
            await showMessage('No database selected', 'Select a MySQL database before exporting SQL.', 'info');
            return;
        }
        this.sqlTransferRunning = true;
        try {
            const baseName = (this.currentDatabase || this.dbFileName || 'database')
                .replace(/\.(db|sqlite|sqlite3)$/i, '')
                .replace(/[^a-z0-9._-]+/gi, '_');
            const { cancelled, error } = await window.ipc.request({
                type: 'exportSql',
                fileName: `${baseName || 'database'}.sql`,
            });
            if (cancelled) return;
            if (error) {
                await showMessage('SQL export failed', error);
                return;
            }
            await showMessage('SQL export completed', 'The SQL file was saved successfully.', 'info');
        } finally {
            this.sqlTransferRunning = false;
        }
    },
};
