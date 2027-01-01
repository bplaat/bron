/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { api, confirmAction, preferences, tableUrl } from './ipc.js';

// The schema editor of the columns, indexes and foreign keys of a table

export const FOREIGN_KEY_ACTIONS = ['NO ACTION', 'RESTRICT', 'CASCADE', 'SET NULL', 'SET DEFAULT'];

export function emptySchemaColumn() {
    return {
        name: '',
        type: 'TEXT',
        nullable: true,
        defaultSql: '',
        primaryKey: false,
        primaryKeyPosition: 0,
        autoIncrement: false,
        generated: false,
        characterSet: null,
        collation: null,
        comment: '',
        extra: '',
    };
}

export function emptySchemaIndex() {
    return { name: '', columns: [], unique: false, primary: false, readOnly: false };
}

export function emptyForeignKey() {
    return {
        name: '',
        column: '',
        referencedTable: '',
        referencedColumn: '',
        onUpdate: 'NO ACTION',
        onDelete: 'NO ACTION',
    };
}

export const schemaMembers = {
    showSchema() {
        if (this.currentTable !== null) this.activeTab = 'schema';
    },

    schemaColumnPayload(column) {
        return {
            ...column,
            name: column.name.trim(),
            type: column.type.trim(),
            defaultSql: (column.defaultSql || '').trim() || null,
        };
    },

    schemaColumnChanged(column) {
        return (
            column.name.trim() !== column.originalName ||
            column.type.trim() !== column.originalType ||
            column.nullable !== column.originalNullable ||
            (column.defaultSql || '').trim() !== column.originalDefaultSql ||
            column.primaryKey !== column.originalPrimaryKey ||
            column.autoIncrement !== column.originalAutoIncrement
        );
    },

    schemaIndexChanged(index) {
        return (
            index.name.trim() !== index.originalName ||
            index.unique !== index.originalUnique ||
            index.columns.join('\0') !== index.originalColumns.join('\0')
        );
    },

    // The optional confirmation is shown as a native dialog: { title, description, confirm }
    async applySchemaChange(change, confirmation = null) {
        if (!this.currentTable || this.schemaSaving) return false;
        if (
            confirmation &&
            !(await confirmAction(confirmation.title, confirmation.description, confirmation.confirm))
        ) {
            return false;
        }
        this.schemaSaving = true;
        this.schemaError = '';
        const table = this.currentTable;
        try {
            const data = await api(tableUrl(table, 'schema'), 'PUT', change);
            if (data.error) {
                this.schemaError = data.error;
                return false;
            }
            this.currentTable = data.table;
            preferences.set('tableName', data.table);
            await this.loadTables();
            await this.openTableView(data.table);
            this.activeTab = 'schema';
            return true;
        } catch (error) {
            this.schemaError = `Schema change failed: ${error.message}`;
            return false;
        } finally {
            this.schemaSaving = false;
        }
    },

    async renameSchemaTable() {
        const newName = this.schemaTableName.trim();
        if (!newName || newName === this.currentTable) return;
        await this.applySchemaChange(
            { action: 'renameTable', newName },
            {
                title: `Rename table ${this.currentTable}?`,
                description: `Queries and views that use the old name ${this.currentTable} will stop working.`,
                confirm: 'Rename',
            },
        );
    },

    async saveSchemaColumn(column) {
        if (!this.schemaColumnChanged(column)) return;
        const definitionChanged =
            column.type.trim() !== column.originalType ||
            column.nullable !== column.originalNullable ||
            (column.defaultSql || '').trim() !== column.originalDefaultSql ||
            column.primaryKey !== column.originalPrimaryKey ||
            column.autoIncrement !== column.originalAutoIncrement;
        await this.applySchemaChange(
            {
                action: 'updateColumn',
                oldName: column.originalName,
                column: this.schemaColumnPayload(column),
            },
            definitionChanged
                ? {
                      title: `Change the definition of ${column.originalName}?`,
                      description: 'The database may rewrite or validate every existing row.',
                      confirm: 'Change column',
                  }
                : null,
        );
    },

    async addSchemaColumn() {
        if (
            await this.applySchemaChange({
                action: 'addColumn',
                column: this.schemaColumnPayload(this.newSchemaColumn),
            })
        ) {
            this.newSchemaColumn = emptySchemaColumn();
        }
    },

    async dropSchemaColumn(column) {
        await this.applySchemaChange(
            { action: 'dropColumn', name: column.originalName },
            {
                title: `Delete column ${column.originalName}?`,
                description: 'All data in this column is removed. This cannot be undone.',
                confirm: 'Delete column',
            },
        );
    },

    async addSchemaIndex() {
        if (
            await this.applySchemaChange({
                action: 'addIndex',
                index: { ...this.newSchemaIndex, name: this.newSchemaIndex.name.trim() },
            })
        ) {
            this.newSchemaIndex = emptySchemaIndex();
        }
    },

    async saveSchemaIndex(index) {
        if (!this.schemaIndexChanged(index)) return;
        await this.applySchemaChange({
            action: 'updateIndex',
            oldName: index.originalName,
            index: { ...index, name: index.name.trim() },
        });
    },

    async dropSchemaIndex(index) {
        await this.applySchemaChange(
            { action: 'dropIndex', name: index.originalName },
            {
                title: `Delete index ${index.originalName}?`,
                description: 'Queries that use this index may become slower.',
                confirm: 'Delete index',
            },
        );
    },

    foreignKeyLabel(foreignKey) {
        const actions = [
            foreignKey.onDelete !== 'NO ACTION' ? `ON DELETE ${foreignKey.onDelete}` : '',
            foreignKey.onUpdate !== 'NO ACTION' ? `ON UPDATE ${foreignKey.onUpdate}` : '',
        ].filter(Boolean);
        const target = `${foreignKey.referencedTable}(${foreignKey.referencedColumns.join(', ') || 'primary key'})`;
        return `${foreignKey.columns.join(', ')} → ${target}${actions.length > 0 ? ` ${actions.join(' ')}` : ''}`;
    },

    async loadReferencedColumns() {
        const table = this.newForeignKey.referencedTable;
        this.referencedColumns = [];
        this.newForeignKey.referencedColumn = '';
        if (!table) return;
        const data = await api(tableUrl(table, 'schema'));
        if (data.error || table !== this.newForeignKey.referencedTable) return;
        this.referencedColumns = data.columns.map((column) => column.name);
        const primaryKey = data.columns.find((column) => column.primaryKey);
        this.newForeignKey.referencedColumn = primaryKey ? primaryKey.name : this.referencedColumns[0] || '';
    },

    async addSchemaForeignKey() {
        const foreignKey = this.newForeignKey;
        const added = await this.applySchemaChange({
            action: 'addForeignKey',
            foreignKey: {
                name: foreignKey.name.trim(),
                columns: [foreignKey.column],
                referencedTable: foreignKey.referencedTable,
                referencedColumns: [foreignKey.referencedColumn],
                onUpdate: foreignKey.onUpdate,
                onDelete: foreignKey.onDelete,
            },
        });
        if (added) {
            this.newForeignKey = { ...this.newForeignKey, name: '', column: '' };
        }
    },

    async dropSchemaForeignKey(foreignKey) {
        await this.applySchemaChange(
            { action: 'dropForeignKey', name: foreignKey.name },
            {
                title: 'Delete foreign key?',
                description: `${this.foreignKeyLabel(foreignKey)} will no longer be enforced.`,
                confirm: 'Delete foreign key',
            },
        );
    },
};
