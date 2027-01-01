/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { api, confirmAction } from './ipc.js';

// MySQL user management

export const usersMembers = {
    async openUsersDialog() {
        if (this.connectionKind !== 'mysql') return;
        this.usersError = '';
        this.cancelEditingUser();
        if (this.openModal('users')) await this.loadUsers();
    },

    closeUsersDialog() {
        if (this.isSavingUser) return;
        if (this.activeModal === 'users') this.closeModal();
        this.cancelEditingUser();
    },

    async loadUsers() {
        this.isLoadingUsers = true;
        this.usersError = '';
        try {
            const data = await api('/api/users');
            if (data.error) {
                this.mysqlUsers = [];
                this.usersError = data.error;
                return;
            }
            this.mysqlUsers = data;
        } catch (error) {
            this.mysqlUsers = [];
            this.usersError = `Failed to load users: ${error.message}`;
        } finally {
            this.isLoadingUsers = false;
        }
    },

    availableUserDatabases(extra = []) {
        const systemDatabases = new Set(['information_schema', 'mysql', 'performance_schema', 'sys']);
        return [...new Set([...this.databases.filter((database) => !systemDatabases.has(database)), ...extra])].sort();
    },

    startCreatingUser() {
        this.usersError = '';
        this.editingUser = true;
        this.isCreatingUser = true;
        this.selectedUserKey = '';
        this.assignableDatabases = this.availableUserDatabases();
        this.userForm = {
            user: '',
            host: '%',
            password: '',
            databases:
                this.currentDatabase && this.assignableDatabases.includes(this.currentDatabase)
                    ? [this.currentDatabase]
                    : [],
            oldUser: null,
            oldHost: null,
        };
    },

    startEditingUser(account) {
        this.usersError = '';
        this.editingUser = true;
        this.isCreatingUser = false;
        this.selectedUserKey = `${account.user}@${account.host}`;
        this.assignableDatabases = this.availableUserDatabases(account.databases);
        this.userForm = {
            user: account.user,
            host: account.host,
            password: '',
            databases: [...account.databases],
            oldUser: account.user,
            oldHost: account.host,
        };
    },

    cancelEditingUser() {
        this.editingUser = false;
        this.isCreatingUser = false;
        this.selectedUserKey = '';
        this.usersError = '';
    },

    async saveUser() {
        if (this.isSavingUser) return;
        this.isSavingUser = true;
        this.usersError = '';
        try {
            const data = await api('/api/users', this.isCreatingUser ? 'POST' : 'PUT', this.userForm);
            if (data.error) {
                const saveError = data.error;
                if (data.reload) {
                    const oldKey = `${this.userForm.oldUser}@${this.userForm.oldHost}`;
                    const newKey = `${this.userForm.user}@${this.userForm.host}`;
                    await this.loadUsers();
                    const currentUser = this.mysqlUsers.find((account) => {
                        const key = `${account.user}@${account.host}`;
                        return key === oldKey || key === newKey;
                    });
                    if (currentUser) this.startEditingUser(currentUser);
                }
                this.usersError = saveError;
                return;
            }
            const savedKey = `${this.userForm.user}@${this.userForm.host}`;
            await this.loadUsers();
            const savedUser = this.mysqlUsers.find((account) => `${account.user}@${account.host}` === savedKey);
            if (savedUser) this.startEditingUser(savedUser);
        } catch (error) {
            this.usersError = `Failed to save user: ${error.message}`;
        } finally {
            this.isSavingUser = false;
        }
    },

    async deleteUser() {
        if (this.isCreatingUser || this.isSavingUser) return;
        const account = `${this.userForm.oldUser}@${this.userForm.oldHost}`;
        const confirmed = await confirmAction(
            `Delete ${account}?`,
            'This immediately removes the account and all of its grants.',
            'Delete user',
        );
        if (!confirmed) return;
        this.isSavingUser = true;
        this.usersError = '';
        try {
            const data = await api('/api/users', 'DELETE', {
                user: this.userForm.oldUser,
                host: this.userForm.oldHost,
            });
            if (data.error) {
                this.usersError = data.error;
                return;
            }
            this.cancelEditingUser();
            await this.loadUsers();
        } catch (error) {
            this.usersError = `Failed to delete user: ${error.message}`;
        } finally {
            this.isSavingUser = false;
        }
    },

    userInitial(user) {
        return (user || '?').slice(0, 1).toUpperCase();
    },

    databaseAccessLabel(account) {
        if (account.databases.length === 0) return 'No full direct grants';
        if (account.databases.length === 1) return `Full access to ${account.databases[0]}`;
        return `${account.databases.length} full direct grants`;
    },
};
