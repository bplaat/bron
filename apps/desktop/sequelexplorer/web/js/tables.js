/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { api, confirmAction, preferences, showMessage, tableUrl } from './ipc.js';
import { formatCellValue, formatSqlValue } from './values.js';

// The table list and the paged, sorted and filtered rows of a table

const PAGE_SIZE = 100;

export const FILTER_OPERATORS = [
    { value: 'contains', label: 'contains' },
    { value: 'notContains', label: 'does not contain' },
    { value: '=', label: '=' },
    { value: '!=', label: '≠' },
    { value: '<', label: '<' },
    { value: '<=', label: '≤' },
    { value: '>', label: '>' },
    { value: '>=', label: '≥' },
    { value: 'startsWith', label: 'begins with' },
    { value: 'endsWith', label: 'ends with' },
    { value: 'isNull', label: 'is NULL' },
    { value: 'isNotNull', label: 'is not NULL' },
];

export function emptyFilter() {
    return { column: '', operator: 'contains', value: '' };
}

export const tablesMembers = {
    async loadTables() {
        const generation = this.viewGeneration;
        try {
            const data = await api('/api/tables');
            if (generation !== this.viewGeneration) return;
            if (data.error) {
                this.browserError = data.error;
                this.tables = [];
                return;
            }
            this.browserError = '';
            this.tables = data;
        } catch (error) {
            if (generation !== this.viewGeneration) return;
            this.browserError = `Failed to load tables: ${error.message}`;
            this.tables = [];
        }
    },

    async selectTable(name) {
        if (name === this.currentTable || this.schemaSaving) return;
        this.currentTable = name;
        this.isCustomQuery = false;
        this.queryText = '';
        preferences.set('tableName', name);
        await this.openTableView(name);
    },

    selectTableFromList(name) {
        this.$refs.tablesList.focus({ preventScroll: true });
        this.selectTable(name);
    },

    onTableListKeydown(event) {
        if (!['ArrowUp', 'ArrowDown', 'Home', 'End'].includes(event.key) || this.tables.length === 0) return;
        event.preventDefault();

        const currentIndex = this.tables.indexOf(this.currentTable);
        let targetIndex;
        if (event.key === 'Home') {
            targetIndex = 0;
        } else if (event.key === 'End') {
            targetIndex = this.tables.length - 1;
        } else if (event.key === 'ArrowUp') {
            targetIndex = currentIndex < 0 ? this.tables.length - 1 : Math.max(0, currentIndex - 1);
        } else {
            targetIndex = currentIndex < 0 ? 0 : Math.min(this.tables.length - 1, currentIndex + 1);
        }

        this.selectTable(this.tables[targetIndex]);
        const option = document.getElementById(`table-option-${targetIndex}`);
        if (option) option.scrollIntoView({ block: 'nearest' });
    },

    async openTableView(name) {
        this.sortColumn = null;
        this.sortDesc = false;
        this.filter = null;
        this.filterDraft = emptyFilter();
        this.activeTab = 'data';
        await this.reloadTable(name);
    },

    // Reloads the rows and schema of a table, keeping the active tab, sort, and filter
    async reloadTable(name = this.currentTable) {
        const generation = ++this.viewGeneration;
        document.title = `Sequel Explorer - ${this.dbFileName} - ${name}`;

        this.isLoading = false;
        this.isQueryRunning = false;
        this.currentOffset = 0;
        this.currentTotal = 0;
        this.currentCursor = null;
        this.isCustomQuery = false;
        this.columns = [];
        this.rows = [];
        this.rowCount = '';
        this.showDataEmpty = false;
        this.showDataLoading = true;
        this.showDataTable = false;
        this.rowActionError = '';
        this.clearSelection();
        this.schemaSql = '';
        this.schemaTableName = name;
        this.schemaColumns = [];
        this.schemaIndexes = [];
        this.schemaForeignKeys = [];
        this.schemaError = '';
        this.schemaLoading = true;

        await this.loadMoreRows(name, generation);
        if (generation !== this.viewGeneration || name !== this.currentTable) return;

        try {
            const data = await api(tableUrl(name, 'schema'));
            if (generation !== this.viewGeneration || name !== this.currentTable) return;
            if (data.error) {
                this.schemaError = data.error;
                return;
            }
            this.schemaSql = data.sql || '';
            this.schemaTableName = data.name;
            this.schemaColumns = data.columns.map((column) => ({
                ...column,
                originalName: column.name,
                defaultSql: column.defaultSql || '',
                originalType: column.type,
                originalNullable: column.nullable,
                originalDefaultSql: column.defaultSql || '',
                originalPrimaryKey: column.primaryKey,
                originalAutoIncrement: column.autoIncrement,
            }));
            this.schemaIndexes = data.indexes.map((index) => ({
                ...index,
                originalName: index.name,
                originalUnique: index.unique,
                originalColumns: [...index.columns],
            }));
            this.schemaForeignKeys = data.foreignKeys;
            this.schemaError = '';
        } catch (error) {
            if (generation !== this.viewGeneration || name !== this.currentTable) return;
            this.schemaError = 'Error loading schema: ' + error.message;
        } finally {
            if (generation === this.viewGeneration && name === this.currentTable) this.schemaLoading = false;
        }
    },

    // Reloads only the rows, used after row writes so the schema does not flicker
    async reloadTableData() {
        const name = this.currentTable;
        if (name === null) return;
        const generation = ++this.viewGeneration;
        this.isLoading = false;
        this.currentOffset = 0;
        this.currentTotal = 0;
        this.currentCursor = null;
        this.rows = [];
        this.showDataEmpty = false;
        this.clearSelection();
        await this.loadMoreRows(name, generation);
    },

    showData() {
        this.activeTab = 'data';
        this.$nextTick(() => this.loadVisibleRows());
    },

    toggleSort(colIdx) {
        if (!this.isTableView()) return;
        const name = this.columns[colIdx].name;
        if (this.sortColumn !== name) {
            this.sortColumn = name;
            this.sortDesc = false;
        } else if (!this.sortDesc) {
            this.sortDesc = true;
        } else {
            this.sortColumn = null;
            this.sortDesc = false;
        }
        this.reloadTableData();
    },

    sortIndicator(colIdx) {
        const column = this.columns[colIdx];
        if (!this.isTableView() || !column || column.name !== this.sortColumn) return '';
        return this.sortDesc ? '▼' : '▲';
    },

    filterNeedsValue() {
        return this.filterDraft.operator !== 'isNull' && this.filterDraft.operator !== 'isNotNull';
    },

    applyFilter() {
        const { column, operator, value } = this.filterDraft;
        if (!column) return this.clearFilter();
        this.filter = { column, operator, value: this.filterNeedsValue() ? value : '' };
        this.reloadTableData();
    },

    clearFilter() {
        this.filterDraft = emptyFilter();
        if (this.filter === null) return;
        this.filter = null;
        this.reloadTableData();
    },

    async refresh() {
        if (!this.dbOpened || this.isRowActionRunning || this.schemaSaving) return;
        if (this.connectionKind === 'mysql') await this.loadDatabases();
        if (this.connectionKind === 'mysql' && !this.currentDatabase) return;
        await this.loadTables();
        if (this.currentTable !== null && !this.tables.includes(this.currentTable)) {
            this.clearTableView();
        } else if (this.isCustomQuery) {
            await this.runDataQuery();
        } else if (this.currentTable !== null) {
            await this.reloadTable();
        }
    },

    clearTableView() {
        this.viewGeneration += 1;
        this.currentTable = null;
        this.isCustomQuery = false;
        this.isLoading = false;
        this.isQueryRunning = false;
        this.showDataLoading = false;
        this.showDataTable = false;
        this.showDataEmpty = false;
        this.rows = [];
        this.columns = [];
        this.rowCount = '';
        this.clearSelection();
        if (this.activeTab === 'schema') this.activeTab = 'data';
        document.title = `Sequel Explorer - ${this.dbFileName}`;
    },

    loadVisibleRows() {
        if (
            typeof IntersectionObserver === 'function' ||
            !this.currentTable ||
            this.isCustomQuery ||
            this.showDataEmpty
        )
            return;
        const sentinel = this.$refs.loadSentinel;
        if (sentinel.getClientRects().length === 0) return;
        const bounds = sentinel.parentElement.getBoundingClientRect();
        const rect = sentinel.getBoundingClientRect();
        if (rect.top <= bounds.bottom + 200 && rect.bottom >= bounds.top - 200) {
            this.loadMoreRows(this.currentTable);
        }
    },

    async loadMoreRows(tableName, generation = this.viewGeneration) {
        if (generation !== this.viewGeneration || tableName !== this.currentTable) return;
        if (this.isLoading) return;
        if (this.currentOffset > 0 && this.currentOffset >= this.currentTotal) return;

        const offset = this.currentOffset;
        this.isLoading = true;
        this.showDataLoading = true;

        try {
            const params = new URLSearchParams({ offset, limit: PAGE_SIZE });
            if (this.currentCursor) params.set('cursor', this.currentCursor);
            if (this.sortColumn !== null) {
                params.set('sort', this.sortColumn);
                params.set('desc', this.sortDesc);
            }
            if (this.filter !== null) {
                params.set('filter_column', this.filter.column);
                params.set('filter_operator', this.filter.operator);
                params.set('filter_value', this.filter.value);
            }
            const data = await api(`${tableUrl(tableName, 'data')}?${params}`);
            if (generation !== this.viewGeneration || tableName !== this.currentTable) return;

            if (data.error) {
                this.dataEmptyText = 'Error: ' + data.error;
                this.showDataEmpty = true;
                return;
            }

            if (offset === 0) {
                this.currentTotal = data.total;
                this.rowCount = `${data.total.toLocaleString()} ${this.filter !== null ? 'matching ' : ''}rows`;
                this.columns = data.columns;
                this.showDataTable = true;
                if (data.rows.length === 0) {
                    this.dataEmptyText = this.filter !== null ? 'No rows match the filter' : 'No rows';
                    this.showDataEmpty = true;
                    return;
                }
            }

            this.appendRows(data.rows);
            this.currentOffset = offset + data.rows.length;
            this.currentCursor = data.nextCursor;
            if (data.rows.length > 0) this.$nextTick(() => this.loadVisibleRows());
        } catch (error) {
            if (generation !== this.viewGeneration || tableName !== this.currentTable) return;
            this.dataEmptyText = `Failed to load rows: ${error.message}`;
            this.showDataEmpty = true;
        } finally {
            if (generation === this.viewGeneration && tableName === this.currentTable) {
                this.showDataLoading = false;
                this.isLoading = false;
            }
        }
    },

    appendRows(rows) {
        this.rows = this.rows.concat(rows);
    },

    isTableView() {
        return this.currentTable !== null && !this.isCustomQuery;
    },

    hasPrimaryKey() {
        return this.columns.some((column) => column.isPrimaryKey);
    },

    isGeneratedColumn(name) {
        return this.schemaColumns.some((column) => column.originalName === name && column.generated);
    },

    formatCellValue(cell, colIdx) {
        return formatCellValue(cell, this.columns[colIdx]);
    },

    formatSqlValue(cell) {
        return formatSqlValue(cell, this.connectionKind === 'mysql');
    },

    quoteIdentifier(identifier) {
        if (this.connectionKind === 'mysql') return '`' + identifier.replace(/`/g, '``') + '`';
        return '"' + identifier.replace(/"/g, '""') + '"';
    },

    openTableMenu(name, event) {
        if (this.schemaSaving || this.sqlTransferRunning) return;
        event.preventDefault();
        this.rowMenu = null;
        this.tableMenu = {
            name,
            x: Math.max(8, Math.min(event.clientX, window.innerWidth - 248)),
            y: Math.max(8, Math.min(event.clientY, window.innerHeight - 160)),
        };
    },

    openCurrentTableMenu(event) {
        if (this.currentTable === null) return;
        const opened = this.tableMenu && this.tableMenu.name === this.currentTable;
        this.closeMenus();
        if (opened) return;
        const rect = event.currentTarget.getBoundingClientRect();
        this.tableMenu = {
            name: this.currentTable,
            x: Math.min(rect.left, window.innerWidth - 248),
            y: rect.bottom + 4,
        };
    },

    // Table actions apply to the right-clicked table, or to the selected table from other menus
    tableActionTarget() {
        const name = this.tableMenu ? this.tableMenu.name : this.currentTable;
        this.closeMenus();
        return this.schemaSaving || this.sqlTransferRunning ? null : name;
    },

    openCreateTableDialog() {
        if (!this.dbOpened || (this.connectionKind === 'mysql' && !this.currentDatabase)) return;
        this.openFormDialog({ kind: 'createTable', title: 'New table', submitLabel: 'Create table' });
    },

    openDuplicateTableDialog() {
        const name = this.tableActionTarget();
        if (!name) return;
        this.openFormDialog({
            kind: 'duplicateTable',
            title: `Duplicate ${name}`,
            submitLabel: 'Duplicate',
            source: name,
            name: `${name}_copy`,
        });
    },

    truncateTable() {
        return this.runTableOperation('truncate');
    },

    dropTable() {
        return this.runTableOperation('drop');
    },

    async submitForm() {
        if (this.isSubmittingForm) return;
        const form = this.form;
        const name = form.name.trim();
        if (!name) {
            this.formError = 'A name is required';
            return;
        }
        this.isSubmittingForm = true;
        this.formError = '';
        try {
            let data;
            if (form.kind === 'createTable') {
                data = await api('/api/tables', 'POST', { name });
            } else if (form.kind === 'duplicateTable') {
                data = await api(tableUrl(form.source, 'operation'), 'POST', {
                    action: 'duplicate',
                    newName: name,
                    withData: form.withData,
                });
            } else {
                data = await api('/api/databases', 'POST', {
                    name,
                    characterSet: form.characterSet.trim(),
                    collation: form.collation.trim(),
                });
            }
            if (data.error) {
                this.formError = data.error;
                return;
            }
            this.isSubmittingForm = false;
            this.closeFormDialog();
            if (form.kind === 'createDatabase') {
                await this.loadDatabases();
                await this.selectDatabase(name);
            } else {
                await this.loadTables();
                await this.selectTable(data.table);
                if (form.kind === 'createTable') this.activeTab = 'schema';
            }
        } catch (error) {
            this.formError = error.message;
        } finally {
            this.isSubmittingForm = false;
        }
    },

    async runTableOperation(action) {
        const name = this.tableActionTarget();
        if (!name) return;
        const confirmations = {
            truncate: {
                title: `Truncate ${name}?`,
                description: 'All rows are removed and auto increment counters are reset. This cannot be undone.',
                confirm: 'Truncate table',
            },
            drop: {
                title: `Delete table ${name}?`,
                description: 'The table, its rows, indexes, and triggers are removed. This cannot be undone.',
                confirm: 'Delete table',
            },
        };
        const { title, description, confirm } = confirmations[action];
        if (!(await confirmAction(title, description, confirm))) return;
        const data = await api(tableUrl(name, 'operation'), 'POST', { action });
        if (data.error) {
            await showMessage(`Could not ${action} ${name}`, data.error);
            return;
        }
        await this.loadTables();
        if (name !== this.currentTable) return;
        if (action === 'drop') {
            this.clearTableView();
        } else {
            await this.reloadTableData();
        }
    },
};
