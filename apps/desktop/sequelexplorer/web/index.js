/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import 'petite-ui/base.css';
import { createApp, isMacosBwebview, onMenuAction } from 'petite-ui';
import './index.css';
import { connectionMembers, supportsUnixSocket } from './js/connection.js';
import { preferences } from './js/ipc.js';
import { modalMembers } from './js/modal.js';
import { queryMembers } from './js/query.js';
import { rowsMembers } from './js/rows.js';
import {
    emptyForeignKey,
    emptySchemaColumn,
    emptySchemaIndex,
    FOREIGN_KEY_ACTIONS,
    schemaMembers,
} from './js/schema.js';
import { emptyFilter, FILTER_OPERATORS, tablesMembers } from './js/tables.js';
import { usersMembers } from './js/users.js';

const ACTIONS = {
    open: 'openDatabase',
    newTable: 'openCreateTableDialog',
    newDatabase: 'openCreateDatabaseDialog',
    dropDatabase: 'dropCurrentDatabase',
    manageUsers: 'openUsersDialog',
    duplicateTable: 'openDuplicateTableDialog',
    truncateTable: 'truncateTable',
    dropTable: 'dropTable',
    addRow: 'openAddRowDialog',
    editRow: 'openEditRowDialog',
    duplicateRows: 'duplicateSelectedRows',
    deleteRows: 'deleteSelectedRows',
    copyRows: 'copySelectedRows',
    copyRowsAsInsert: 'copySelectedRowsAsInsert',
    importSql: 'importSql',
    exportSql: 'exportSql',
    showData: 'showData',
    showSchema: 'showSchema',
    showQuery: 'showQuery',
    runQuery: 'runQuery',
    clearQuery: 'clearQuery',
    refresh: 'refresh',
};

createApp({
    dbPath: '',
    dbFileName: '',
    dbOpened: false,
    connectionKind: '',
    connectionLabel: '',
    connectionTab: 'sqlite',
    connectionError: '',
    activeModal: '',
    browserError: '',
    isConnecting: false,
    isSelectingDatabase: false,
    databases: [],
    currentDatabase: '',
    activeDatabase: '',
    mysqlUsers: [],
    assignableDatabases: [],
    isLoadingUsers: false,
    isSavingUser: false,
    usersError: '',
    editingUser: false,
    isCreatingUser: false,
    selectedUserKey: '',
    userForm: {
        user: '',
        host: '%',
        password: '',
        databases: [],
        oldUser: null,
        oldHost: null,
    },
    supportsUnixSocket,
    mysql: {
        transport: 'tcp',
        host: '127.0.0.1',
        port: 3306,
        socket: '/tmp/mysql.sock',
        user: 'root',
        password: '',
        tls: false,
        remember: true,
    },
    tables: [],
    currentTable: null,
    activeTab: 'data',
    rowCount: '',
    columns: [],
    rows: [],
    showDataTable: false,
    showDataLoading: false,
    showDataEmpty: false,
    dataEmptyText: 'No rows',
    schemaSql: '',
    schemaTableName: '',
    schemaColumns: [],
    schemaIndexes: [],
    schemaError: '',
    schemaLoading: false,
    schemaSaving: false,
    newSchemaColumn: emptySchemaColumn(),
    newSchemaIndex: emptySchemaIndex(),
    queryText: '',
    isCustomQuery: false,
    isQueryRunning: false,
    currentOffset: 0,
    currentTotal: 0,
    currentCursor: null,
    isLoading: false,
    viewGeneration: 0,
    rowActionError: '',
    rawQueryText: '',
    rawQueryColumns: [],
    rawQueryRows: [],
    rawQueryStatus: 'Ready',
    rawQueryError: '',
    rawQueryRunning: false,
    rawQueryHasRun: false,
    rowDialogMode: 'add',
    rowDialogKeys: null,
    rowFields: [],
    rowDialogError: '',
    isSavingRow: false,
    rowMenu: null,
    tableMenu: null,
    connectionMenu: null,
    isRowActionRunning: false,
    selectedRows: [],
    selectionAnchor: null,
    sortColumn: null,
    sortDesc: false,
    filterDraft: emptyFilter(),
    filter: null,
    filterOperators: FILTER_OPERATORS,
    foreignKeyActions: FOREIGN_KEY_ACTIONS,
    schemaForeignKeys: [],
    newForeignKey: emptyForeignKey(),
    referencedColumns: [],
    form: { kind: '', title: '', submitLabel: '', name: '', withData: true, characterSet: '', collation: '' },
    formError: '',
    isSubmittingForm: false,
    sqlTransferRunning: false,

    async init() {
        // macOS has no native titlebar, so empty parts of the top bars drag the window
        if (isMacosBwebview) {
            document.addEventListener('mousedown', (event) => {
                if (
                    event.button !== 0 ||
                    !event.target.closest('.is-titlebar') ||
                    event.target.closest('button, input, select, textarea, a')
                )
                    return;
                window.ipc.send({ type: event.detail === 2 ? 'windowDoubleClick' : 'windowDrag' });
            });
        }
        document.addEventListener('focusin', (event) => {
            const dialog = this.modalElement();
            if (dialog && !dialog.contains(event.target)) dialog.focus();
        });
        for (const type of ['click', 'blur', 'resize']) {
            window.addEventListener(type, () => this.closeMenus());
        }
        window.addEventListener('keydown', (event) => {
            if (event.key === 'Escape') this.closeMenus();
        });
        window.ipc.on('preferences', ({ values }) => (preferences.values = values));
        window.ipc.on('openFile', ({ path }) => this._openDatabaseByPath(path));
        window.ipc.on('restoreLastFile', () => {
            const lastDbPath = preferences.get('dbPath');
            if (lastDbPath) {
                this._openDatabaseByPath(lastDbPath);
            } else {
                this.restoreMysqlConnection();
            }
        });
        onMenuAction(this, ACTIONS);
        if (typeof IntersectionObserver === 'function') {
            const observer = new IntersectionObserver(
                (entries) => {
                    if (entries[0].isIntersecting && this.currentTable && !this.isCustomQuery) {
                        this.loadMoreRows(this.currentTable);
                    }
                },
                { rootMargin: '200px' },
            );
            observer.observe(this.$refs.loadSentinel);
        } else {
            const load = () => this.loadVisibleRows();
            this.$refs.loadSentinel.parentElement.addEventListener('scroll', load, { passive: true });
            window.addEventListener('resize', load);
        }

        const notifyReady = () =>
            requestAnimationFrame(() => requestAnimationFrame(() => window.ipc.send({ type: 'ready' })));
        if (document.readyState === 'complete') {
            notifyReady();
        } else {
            window.addEventListener('load', notifyReady, { once: true });
        }
    },

    // The features of js/, they share the state above
    ...modalMembers,
    ...connectionMembers,
    ...usersMembers,
    ...tablesMembers,
    ...rowsMembers,
    ...schemaMembers,
    ...queryMembers,
}).mount('#app');
