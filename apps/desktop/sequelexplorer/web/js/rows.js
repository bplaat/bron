/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { api, confirmAction, tableUrl } from './ipc.js';
import { base64FromBytes, formatCellValue, isUuidBytes, isUuidColumn, newUuid, parseBlob } from './values.js';

// Row selection, the row menu, the row dialog and row writes

export const rowsMembers = {
    // A row dialog field, new rows default primary keys to the database default
    rowField(column, cell) {
        const type = column.type.toUpperCase();
        // SQLite can store text in a blob column, which is then edited as text
        const isBlob = cell ? cell.kind === 'blob' || (cell.kind === 'null' && column.isBlob) : column.isBlob;
        const isUuid =
            isBlob &&
            (isUuidColumn(column) ||
                (cell && cell.kind === 'blob' && isUuidBytes(Uint8Array.fromBase64(cell.value), column)));
        let mode = column.isPrimaryKey ? 'default' : 'value';
        let value = '';
        if (cell) {
            mode = cell.kind === 'null' ? 'null' : 'value';
            value = cell.kind === 'null' ? '' : formatCellValue(cell, column);
        } else if (isUuid && column.isPrimaryKey) {
            // UUID keys have no database default, so a new row gets a fresh one
            mode = 'value';
            value = newUuid();
        }
        return {
            name: column.name,
            type: column.type,
            isBlob,
            isUuid,
            isPrimaryKey: column.isPrimaryKey,
            inputMode: /INT/.test(type) ? 'numeric' : /REAL|FLOAT|DOUBLE/.test(type) ? 'decimal' : 'text',
            mode,
            value,
            initialMode: mode,
            initialValue: value,
        };
    },

    openRowDialog(mode, row = null) {
        this.rowDialogMode = mode;
        this.rowDialogKeys = row ? this.rowKeys(row) : null;
        this.rowDialogError = '';
        this.rowFields = this.columns
            .map((column, colIdx) => [column, row ? row[colIdx] : null])
            .filter(([column]) => !this.isGeneratedColumn(column.name))
            .map(([column, cell]) => this.rowField(column, cell));
        this.openModal('row');
    },

    openAddRowDialog() {
        if (this.canAddRow()) this.openRowDialog('add');
    },

    openEditRowDialog() {
        if (!this.canEditSelectedRow()) return;
        this.rowMenu = null;
        this.openRowDialog('edit', this.rows[this.selectedRows[0]]);
    },

    closeRowDialog() {
        if (this.isSavingRow) return;
        if (this.activeModal === 'row') this.closeModal();
        this.rowFields = [];
        this.rowDialogError = '';
    },

    rowValueModes() {
        const modes = [
            { value: 'value', label: 'Value' },
            { value: 'null', label: 'NULL' },
        ];
        if (this.rowDialogMode === 'add') modes.push({ value: 'default', label: 'Default' });
        return modes;
    },

    canAddRow() {
        return this.isTableView() && this.columns.length > 0;
    },

    canEditSelectedRow() {
        return this.isTableView() && this.hasPrimaryKey() && this.selectedRows.length === 1 && !this.isRowActionRunning;
    },

    canDuplicateSelectedRows() {
        return this.isTableView() && this.selectedRows.length > 0 && !this.isRowActionRunning && !this.schemaLoading;
    },

    canDeleteSelectedRows() {
        return this.isTableView() && this.hasPrimaryKey() && this.selectedRows.length > 0 && !this.isRowActionRunning;
    },

    rowActionTitle(action) {
        if (action !== 'duplicate' && this.isTableView() && !this.hasPrimaryKey()) {
            return `Rows can only be ${action === 'edit' ? 'edited' : 'deleted'} in tables with a primary key`;
        }
        if (this.selectedRows.length === 0) return 'Select a row first';
        if (action === 'edit') return this.selectedRows.length === 1 ? 'Edit the selected row' : 'Select a single row';
        return this.rowMenuLabel(
            `${action === 'delete' ? 'Delete' : 'Duplicate'} the selected row`,
            `${action === 'delete' ? 'Delete' : 'Duplicate'} the selected rows`,
        );
    },

    menuColumnName() {
        const column = this.rowMenu && this.columns[this.rowMenu.colIdx];
        return column ? column.name : '';
    },

    foreignKeyOf(colIdx) {
        const column = this.columns[colIdx];
        return column && column.foreignKey ? column.foreignKey : null;
    },

    isRowSelected(rowIdx) {
        return this.selectedRows.includes(rowIdx);
    },

    // Also closes the row menu, which points at rows that are being cleared or replaced
    clearSelection() {
        this.selectedRows = [];
        this.selectionAnchor = null;
        this.rowMenu = null;
    },

    selectRow(rowIdx, event) {
        if (event.target.closest('button, input')) return;
        if (event.shiftKey && this.selectionAnchor !== null) {
            const start = Math.min(this.selectionAnchor, rowIdx);
            const end = Math.max(this.selectionAnchor, rowIdx);
            this.selectedRows = Array.from({ length: end - start + 1 }, (_, index) => start + index);
            return;
        }
        if (event.metaKey || event.ctrlKey) {
            this.selectedRows = this.isRowSelected(rowIdx)
                ? this.selectedRows.filter((index) => index !== rowIdx)
                : [...this.selectedRows, rowIdx];
        } else {
            this.selectedRows = [rowIdx];
        }
        this.selectionAnchor = rowIdx;
    },

    onDataKeydown(event) {
        if (this.activeModal || event.target.closest('input, select, textarea')) return;
        const command = event.metaKey || event.ctrlKey;
        if (command && event.key.toLowerCase() === 'a') {
            event.preventDefault();
            this.selectedRows = this.rows.map((_, index) => index);
        } else if (command && event.key.toLowerCase() === 'c' && this.selectedRows.length > 0) {
            event.preventDefault();
            this.copySelectedRows();
        } else if (event.key === 'Enter' && this.canEditSelectedRow()) {
            event.preventDefault();
            this.openEditRowDialog();
        } else if ((event.key === 'Delete' || event.key === 'Backspace') && this.selectedRows.length > 0) {
            event.preventDefault();
            this.deleteSelectedRows();
        } else if (event.key === 'Escape') {
            this.clearSelection();
        }
    },

    sortedSelection() {
        return [...this.selectedRows].sort((a, b) => a - b).filter((index) => index < this.rows.length);
    },

    rowKeys(row) {
        return Object.fromEntries(
            this.columns
                .map((column, index) => [column, row[index]])
                .filter(([column]) => column.isPrimaryKey)
                .map(([column, value]) => [column.name, value]),
        );
    },

    openRowMenu(rowIdx, colIdx, event) {
        if (this.columns.length === 0) return;
        event.preventDefault();
        if (!this.isRowSelected(rowIdx)) {
            this.selectedRows = [rowIdx];
            this.selectionAnchor = rowIdx;
        }
        this.tableMenu = null;
        this.rowMenu = {
            colIdx,
            rowIdx,
            x: Math.max(8, Math.min(event.clientX, window.innerWidth - 248)),
            y: Math.max(8, Math.min(event.clientY, window.innerHeight - 300)),
        };
    },

    rowMenuLabel(singular, plural) {
        return this.selectedRows.length > 1 ? `${plural} (${this.selectedRows.length})` : singular;
    },

    canSetMenuCellNull() {
        const menu = this.rowMenu;
        if (!menu || !this.canWriteCell(menu.colIdx) || !this.rows[menu.rowIdx]) return false;
        const cell = this.rows[menu.rowIdx][menu.colIdx];
        const schemaColumn = this.schemaColumns.find((column) => column.name === this.columns[menu.colIdx].name);
        return cell.kind !== 'null' && (!schemaColumn || schemaColumn.nullable);
    },

    async copySelectedRows() {
        if (this.selectedRows.length === 0) return;
        const text = this.sortedSelection()
            .map((rowIdx) => this.rows[rowIdx].map((cell, colIdx) => this.formatCellValue(cell, colIdx)).join('\t'))
            .join('\n');
        this.rowMenu = null;
        await navigator.clipboard.writeText(text);
    },

    async copySelectedRowsAsInsert() {
        if (!this.isTableView() || this.selectedRows.length === 0) return;
        const columns = this.columns.map((column) => this.quoteIdentifier(column.name)).join(', ');
        const values = this.sortedSelection()
            .map((rowIdx) => `(${this.rows[rowIdx].map((cell) => this.formatSqlValue(cell)).join(', ')})`)
            .join(',\n    ');
        this.rowMenu = null;
        await navigator.clipboard.writeText(
            `INSERT INTO ${this.quoteIdentifier(this.currentTable)} (${columns}) VALUES\n    ${values};`,
        );
    },

    async setMenuCellNull() {
        const menu = this.rowMenu;
        if (!menu) return;
        this.rowMenu = null;
        await this.saveCell(menu.rowIdx, menu.colIdx, { kind: 'null', value: null });
    },

    // Runs a write against the current table and reloads it, keeping the sort and filter
    async runRowAction(label, request) {
        if (this.isRowActionRunning || !this.isTableView()) return;
        const table = this.currentTable;
        const generation = this.viewGeneration;
        this.isRowActionRunning = true;
        this.rowActionError = '';
        try {
            const data = await request(table);
            if (generation !== this.viewGeneration || table !== this.currentTable) return;
            if (data.error) throw new Error(data.error);
            this.rowMenu = null;
            await this.reloadTableData();
        } catch (error) {
            if (generation !== this.viewGeneration || table !== this.currentTable) return;
            this.rowActionError = `Could not ${label}: ${error.message}`;
        } finally {
            this.isRowActionRunning = false;
            this.rowMenu = null;
        }
    },

    async deleteSelectedRows() {
        if (!this.canDeleteSelectedRows()) return;
        const rows = this.sortedSelection().map((rowIdx) => this.rowKeys(this.rows[rowIdx]));
        this.rowMenu = null;
        const confirmed = await confirmAction(
            rows.length === 1
                ? `Delete this row from ${this.currentTable}?`
                : `Delete ${rows.length} rows from ${this.currentTable}?`,
            'This cannot be undone.',
            rows.length === 1 ? 'Delete row' : 'Delete rows',
        );
        if (!confirmed) return;
        await this.runRowAction('delete rows', (table) => api(tableUrl(table, 'data'), 'DELETE', { rows }));
    },

    // Copies the selected rows, letting the database generate auto increment and rowid keys
    async duplicateSelectedRows() {
        if (!this.canDuplicateSelectedRows()) return;
        const primaryKeys = this.schemaColumns.filter((column) => column.primaryKey);
        const generatedKey = (column) =>
            column.autoIncrement ||
            (this.connectionKind === 'sqlite' && primaryKeys.length === 1 && column.type.toUpperCase() === 'INTEGER');
        const generated = new Set(primaryKeys.filter(generatedKey).map((column) => column.name));
        for (const column of this.schemaColumns) {
            if (column.generated) generated.add(column.name);
        }
        const rows = this.sortedSelection().map((rowIdx) =>
            Object.fromEntries(
                this.columns.map((column, colIdx) => [
                    column.name,
                    generated.has(column.name) ? null : this.rows[rowIdx][colIdx],
                ]),
            ),
        );
        if (rows.length === 0) return;
        await this.runRowAction('duplicate rows', (table) => api(tableUrl(table, 'data'), 'POST', { rows }));
    },

    newRowValue(field) {
        if (field.mode === 'default') return null;
        if (field.mode === 'null') return { kind: 'null', value: null };
        const type = field.type.toUpperCase();
        if (field.isBlob) {
            const bytes = parseBlob(field.value);
            if (!bytes) throw new Error(`${field.name} must be a UUID or hex bytes`);
            if (field.isUuid && bytes.length !== 16) throw new Error(`${field.name} must be a 16 byte UUID`);
            return { kind: 'blob', value: base64FromBytes(bytes) };
        }
        if (/INT/.test(type)) {
            if (!/^[-+]?\d+$/.test(field.value.trim())) throw new Error(`${field.name} must be an integer`);
            return { kind: 'integer', value: field.value.trim() };
        }
        if (/REAL|FLOAT|DOUBLE/.test(type)) {
            const value = Number(field.value);
            if (field.value.trim() === '' || !Number.isFinite(value)) {
                throw new Error(`${field.name} must be a number`);
            }
            return { kind: 'float', value };
        }
        return { kind: 'text', value: field.value };
    },

    // Inserts a new row, or writes only the changed columns of the edited row
    async saveRowDialog() {
        if (this.isSavingRow || !this.currentTable) return;
        const isAdd = this.rowDialogMode === 'add';
        this.rowDialogError = '';
        let values;
        try {
            const fields = isAdd
                ? this.rowFields
                : this.rowFields.filter(
                      (field) => field.mode !== field.initialMode || field.value !== field.initialValue,
                  );
            values = Object.fromEntries(fields.map((field) => [field.name, this.newRowValue(field)]));
        } catch (error) {
            this.rowDialogError = error.message;
            return;
        }
        if (!isAdd && Object.keys(values).length === 0) {
            this.closeRowDialog();
            return;
        }

        this.isSavingRow = true;
        const table = this.currentTable;
        const generation = this.viewGeneration;
        try {
            const data = isAdd
                ? await api(tableUrl(table, 'data'), 'POST', { rows: [values] })
                : await api(tableUrl(table, 'data'), 'PUT', { values, keys: this.rowDialogKeys });
            if (generation !== this.viewGeneration || table !== this.currentTable) return;
            if (data.error) {
                this.rowDialogError = data.error;
                return;
            }
            this.isSavingRow = false;
            this.closeRowDialog();
            await this.reloadTableData();
        } catch (error) {
            if (generation !== this.viewGeneration || table !== this.currentTable) return;
            this.rowDialogError = `Could not save row: ${error.message}`;
        } finally {
            if (generation === this.viewGeneration && table === this.currentTable) {
                this.isSavingRow = false;
            }
        }
    },

    // Cells of key tables can be written, except generated columns
    canWriteCell(colIdx) {
        const column = this.columns[colIdx];
        return (
            this.isTableView() && column !== undefined && !this.isGeneratedColumn(column.name) && this.hasPrimaryKey()
        );
    },

    // Double clicking a row opens it in the edit dialog
    editRowAt(rowIdx, event) {
        if (event.target.closest('button')) return;
        this.selectedRows = [rowIdx];
        this.selectionAnchor = rowIdx;
        this.openEditRowDialog();
    },

    async saveCell(rowIdx, colIdx, value) {
        const generation = this.viewGeneration;
        const table = this.currentTable;
        const column = this.columns[colIdx];
        const row = this.rows[rowIdx];
        try {
            const data = await api(tableUrl(table, 'data'), 'PUT', {
                values: { [column.name]: value },
                keys: this.rowKeys(row),
            });
            if (generation !== this.viewGeneration || table !== this.currentTable) return;
            if (data.error) {
                this.rowActionError = `Could not save ${column.name}: ${data.error}`;
                return;
            }
            // Changing a key moves the row in the key ordered view, so reload instead of patching
            if (column.isPrimaryKey) {
                await this.reloadTableData();
                return;
            }
            row[colIdx] = value;
            this.rows = [...this.rows];
        } catch (error) {
            if (generation !== this.viewGeneration || table !== this.currentTable) return;
            this.rowActionError = `Could not save ${column.name}: ${error.message}`;
        }
    },

    rowFieldPlaceholder(field) {
        if (field.isUuid) return '00000000-0000-0000-0000-000000000000';
        return field.isBlob ? 'Hex bytes, for example 0A1B2C' : `Enter ${field.name}`;
    },
};
