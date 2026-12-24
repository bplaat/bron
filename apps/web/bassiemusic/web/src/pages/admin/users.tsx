/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { useState } from 'preact/hooks';
import { type Report, type User, type UserCreateBody, type UserRole } from '../../../src-gen/api.ts';
import { IconButton } from '../../components/buttons.tsx';
import { ListState } from '../../components/card-list.tsx';
import { ConfirmDialog, Dialog } from '../../components/dialog.tsx';
import { SelectField, SubmitButton, TextField } from '../../components/form.tsx';
import { AccountMultipleIcon, DeleteIcon, LoginIcon, PencilIcon, PlusIcon } from '../../components/icons.tsx';
import { PageHeader } from '../../components/page-header.tsx';
import { useInfiniteList } from '../../hooks/use-infinite-list.ts';
import { navigate, usePageTitle } from '../../navigation.ts';
import { request, sendJson } from '../../services/api.service.ts';
import { $authConfig, loginAsUser } from '../../services/auth.service.ts';
import { errorText, formatDate, t } from '../../services/i18n.service.ts';
import { $authUser } from '../../services/session.service.ts';
import { showToast } from '../../services/toast.service.ts';
import { updateUser } from '../../services/users.service.ts';
import { showSaveResult } from '../settings/account.tsx';

type OpenDialog = { type: 'edit'; user: User | null } | { type: 'delete' | 'login'; user: User };

const fullName = (user: User) => `${user.firstName} ${user.lastName}`;

export function AdminUsersPage() {
    usePageTitle(t('nav.users'));
    const list = useInfiniteList<User>('/api/users?limit=50');
    const [dialog, setDialog] = useState<OpenDialog | null>(null);
    const close = () => setDialog(null);
    const roles = { normal: t('user.role_normal'), admin: t('user.role_admin') };

    async function deleteUser({ id }: User) {
        const res = await request(`/api/users/${id}`, { method: 'DELETE' });
        if (res.ok) list.setItems((users) => users.filter((user) => user.id !== id));
        else showToast(t('app.save_error'), { error: true });
    }

    async function loginAs({ id }: User) {
        if (await loginAsUser(id)) navigate('/');
        else showToast(t('app.save_error'), { error: true });
    }

    function handleSaved(saved: User) {
        list.setItems((users) =>
            users.some((user) => user.id === saved.id)
                ? users.map((user) => (user.id === saved.id ? saved : user))
                : [...users, saved],
        );
        close();
    }

    return (
        <>
            <PageHeader title={t('nav.users')}>
                <button class="button" type="button" onClick={() => setDialog({ type: 'edit', user: null })}>
                    <PlusIcon />
                    <span>{t('users.create')}</span>
                </button>
            </PageHeader>
            {list.items.length > 0 && (
                <table class="table is-fullwidth users">
                    <thead>
                        <tr>
                            <th>{t('users.name')}</th>
                            <th class="is-hidden-mobile">{t('user.role')}</th>
                            <th class="is-hidden-touch">{t('users.created')}</th>
                            <th aria-label={t('track.actions')} />
                        </tr>
                    </thead>
                    <tbody>
                        {list.items.map((user) => (
                            <tr key={user.id}>
                                <td>
                                    <strong>{fullName(user)}</strong>
                                    <br />
                                    {user.email}
                                </td>
                                <td class="is-hidden-mobile">{roles[user.role]}</td>
                                <td class="is-hidden-touch">{formatDate(user.createdAt)}</td>
                                <td>
                                    <div class="buttons">
                                        {user.id !== $authUser.value!.id && (
                                            <IconButton
                                                icon={LoginIcon}
                                                label={t('users.login_as')}
                                                onClick={() => setDialog({ type: 'login', user })}
                                            />
                                        )}
                                        <IconButton
                                            icon={PencilIcon}
                                            label={t('users.edit')}
                                            onClick={() => setDialog({ type: 'edit', user })}
                                        />
                                        <IconButton
                                            icon={DeleteIcon}
                                            label={t('users.delete')}
                                            onClick={() => setDialog({ type: 'delete', user })}
                                        />
                                    </div>
                                </td>
                            </tr>
                        ))}
                    </tbody>
                </table>
            )}
            <ListState list={list} icon={AccountMultipleIcon} empty={t('users.empty')} />

            {dialog?.type === 'edit' && (
                <UserDialog user={dialog.user} roles={roles} onSaved={handleSaved} onClose={close} />
            )}
            {dialog?.type === 'delete' && (
                <ConfirmDialog
                    title={t('users.delete')}
                    message={t('users.delete_confirm', fullName(dialog.user))}
                    confirmLabel={t('app.delete')}
                    onConfirm={() => deleteUser(dialog.user)}
                    onClose={close}
                />
            )}
            {dialog?.type === 'login' && (
                <ConfirmDialog
                    title={t('users.login_as')}
                    message={t('users.login_as_confirm', fullName(dialog.user))}
                    confirmLabel={t('users.login_as')}
                    danger={false}
                    onConfirm={() => loginAs(dialog.user)}
                    onClose={close}
                />
            )}
        </>
    );
}

interface UserDialogProps {
    // Null to create a user
    user: User | null;
    roles: Record<UserRole, string>;
    onSaved: (user: User) => void;
    onClose: () => void;
}

function UserDialog({ user, roles, onSaved, onClose }: UserDialogProps) {
    const { passwordEnabled, oidcName, oidcRolesSynced } = $authConfig.value;
    const [firstName, setFirstName] = useState(user?.firstName ?? '');
    const [lastName, setLastName] = useState(user?.lastName ?? '');
    const [email, setEmail] = useState(user?.email ?? '');
    const [password, setPassword] = useState('');
    const [role, setRole] = useState<UserRole>(user?.role ?? 'normal');
    const [report, setReport] = useState<Report | null>(null);
    const [loading, setLoading] = useState(false);
    // The role of a linked user comes from the groups of the OIDC provider
    const roleSynced = oidcRolesSynced && user?.oidcLinked;

    async function handleSubmit() {
        setLoading(true);
        const body: UserCreateBody = { firstName, lastName, email, password: password || undefined, role };
        const result = await (user ? updateUser(user, body) : sendJson<User>('/api/users', 'POST', body));
        setLoading(false);
        setReport(result.report);
        showSaveResult(result.report, t('settings.saved'));
        if (result.data) onSaved(result.data);
    }

    return (
        <Dialog
            title={t(user ? 'users.edit' : 'users.create')}
            onClose={onClose}
            onSubmit={handleSubmit}
            footer={
                <>
                    <button class="button" type="button" onClick={onClose}>
                        {t('app.cancel')}
                    </button>
                    <SubmitButton loading={loading}>{t(user ? 'app.save' : 'app.create')}</SubmitButton>
                </>
            }
        >
            <div class="field-row">
                <TextField
                    id="user-first-name"
                    label={t('user.first_name')}
                    error={errorText(report, 'first_name')}
                    autocomplete="off"
                    required
                    value={firstName}
                    onValue={setFirstName}
                />
                <TextField
                    id="user-last-name"
                    label={t('user.last_name')}
                    error={errorText(report, 'last_name')}
                    autocomplete="off"
                    required
                    value={lastName}
                    onValue={setLastName}
                />
            </div>
            <TextField
                id="user-email"
                label={t('user.email')}
                error={errorText(report, 'email')}
                type="email"
                autocomplete="off"
                required
                value={email}
                onValue={setEmail}
            />
            {passwordEnabled && (
                <TextField
                    id="user-password"
                    label={t('login.password')}
                    error={errorText(report, 'password')}
                    help={user ? t('users.password_keep') : oidcName && t('users.password_optional', oidcName)}
                    type="password"
                    autocomplete="new-password"
                    required={!user && !oidcName}
                    value={password}
                    onValue={setPassword}
                />
            )}
            <SelectField
                id="user-role"
                label={t('user.role')}
                error={errorText(report, 'role')}
                help={roleSynced ? t('users.role_synced', oidcName ?? '') : undefined}
                disabled={roleSynced}
                value={role}
                options={roles}
                onValue={setRole}
            />
        </Dialog>
    );
}
