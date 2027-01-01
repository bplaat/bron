/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { formatCellValue } from './values.js';

// Data queries and the raw SQL query tab

let rawQueryGeneration = 0;

// Drops the result of a running raw query, like when the connection closes
export function invalidateRawQuery() {
    rawQueryGeneration += 1;
}

export const queryMembers = {
    showQuery() {
        this.activeTab = 'query';
    },

    async navigateToForeignKey(table, column, cell) {
        this.queryText = `SELECT * FROM ${this.quoteIdentifier(table)} WHERE ${this.quoteIdentifier(column)} = ${this.formatSqlValue(cell)}`;
        await this.runDataQuery();
    },

    runQuery() {
        return this.activeTab === 'query' ? this.runRawQuery() : this.runDataQuery();
    },

    async runDataQuery() {
        const sql = this.queryText.trim();
        // Guard against re-entry, the same query can be triggered by the input, the button and a shortcut
        if (!sql || this.isQueryRunning) return;

        const generation = ++this.viewGeneration;
        this.isLoading = false;
        this.isQueryRunning = true;
        this.isCustomQuery = true;
        this.activeTab = 'data';
        this.currentOffset = 0;
        this.currentTotal = 0;
        this.currentCursor = null;
        this.columns = [];
        this.rows = [];
        this.rowCount = '';
        this.showDataEmpty = false;
        this.showDataLoading = true;
        this.showDataTable = false;
        this.clearSelection();

        try {
            const data = await window.ipc.request({ type: 'runQuery', sql });
            if (generation !== this.viewGeneration) return;

            if (data.error) {
                this.dataEmptyText = 'Error: ' + data.error;
                this.showDataEmpty = true;
                return;
            }

            this.rowCount = data.truncated
                ? `${data.rows.length.toLocaleString()}+ rows`
                : `${data.rows.length.toLocaleString()} rows`;
            this.columns = data.columns;
            this.showDataTable = true;

            if (data.rows.length === 0) {
                this.dataEmptyText = 'No rows';
                this.showDataEmpty = true;
                return;
            }

            this.appendRows(data.rows);
        } catch (error) {
            if (generation !== this.viewGeneration) return;
            this.dataEmptyText = `Query failed: ${error.message}`;
            this.showDataEmpty = true;
        } finally {
            if (generation === this.viewGeneration) {
                this.isQueryRunning = false;
                this.showDataLoading = false;
            }
        }
    },

    clearQuery() {
        this.queryText = '';
        this.isCustomQuery = false;
        if (this.currentTable) {
            this.openTableView(this.currentTable);
        } else {
            this.clearTableView();
        }
    },

    onRawQueryKeydown(event) {
        if (event.key === 'Enter' && (event.metaKey || event.ctrlKey)) {
            event.preventDefault();
            this.runRawQuery();
        }
    },

    async runRawQuery() {
        const sql = this.rawQueryText.trim();
        if (!sql || this.rawQueryRunning) return;

        this.rawQueryRunning = true;
        this.rawQueryHasRun = true;
        this.rawQueryError = '';
        this.rawQueryColumns = [];
        this.rawQueryRows = [];
        this.rawQueryStatus = 'Running...';
        const generation = ++rawQueryGeneration;
        const startedAt = performance.now();
        let changed = false;
        try {
            const data = await window.ipc.request({ type: 'runRawQuery', sql });
            if (generation !== rawQueryGeneration) return;
            const elapsed = Math.max(1, Math.round(performance.now() - startedAt));
            if (data.error) {
                this.rawQueryError = data.error;
                this.rawQueryStatus = `Failed in ${elapsed} ms`;
                return;
            }

            this.rawQueryColumns = data.columns;
            this.rawQueryRows = data.rows;
            const parts = [];
            if (data.statements > 1) parts.push(`${data.statements} statements`);
            if (data.columns.length > 0) {
                parts.push(`${data.rows.length.toLocaleString()}${data.truncated ? '+' : ''} rows`);
            }
            if (data.affectedRows > 0) parts.push(`${data.affectedRows.toLocaleString()} rows affected`);
            if (parts.length === 0) parts.push('Statement executed');
            this.rawQueryStatus = `${parts.join(', ')} in ${elapsed} ms`;
            changed = data.affectedRows > 0 || data.columns.length === 0;
        } catch (error) {
            if (generation !== rawQueryGeneration) return;
            const elapsed = Math.max(1, Math.round(performance.now() - startedAt));
            this.rawQueryError = error.message;
            this.rawQueryStatus = `Failed in ${elapsed} ms`;
        } finally {
            if (generation === rawQueryGeneration) this.rawQueryRunning = false;
        }
        // Writes and schema changes make the browser stale
        if (changed) await this.refreshBrowserAfterWrite();
    },

    async refreshBrowserAfterWrite() {
        await this.loadTables();
        if (this.currentTable !== null && !this.tables.includes(this.currentTable)) {
            this.clearTableView();
        } else if (this.currentTable !== null && !this.isCustomQuery) {
            await this.reloadTable();
        }
    },

    // Render helpers can run for rows that are being replaced, so missing columns are tolerated
    formatRawQueryCell(cell, columnIdx) {
        return formatCellValue(cell, this.rawQueryColumns[columnIdx]);
    },
};
