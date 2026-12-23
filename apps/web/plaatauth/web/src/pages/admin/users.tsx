/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import {
    Avatar,
    Badge,
    Button,
    Card,
    ConfirmDialog,
    ContentSaveIcon,
    DeleteOutlineIcon,
    Dialog,
    Form,
    FormActions,
    FormCheckbox,
    FormField,
    FormInput,
    FormMessage,
    FormRow,
    FormSelect,
    IconText,
    LoadingText,
    Page,
    PageTitle,
    PencilIcon,
    PlusIcon,
    SecondaryButton,
    ShieldKeyIcon,
    SmallIconButton,
    Table,
} from 'plaatui';
import { useEffect, useState } from 'preact/hooks';
import { type Report, type User, type UserBody, type UserRole } from '../../../src-gen/api.ts';
import { AdminLayout } from '../../components/admin-layout.tsx';
import { createUser, deleteUser, listUsers, resetUserMfa, updateUser } from '../../services/admin.service.ts';
import { $authUser } from '../../services/auth.service.ts';
import { errorText, formatDate, t } from '../../services/i18n.service.ts';
import { initials } from '../../utils.ts';

const EMPTY_FORM: UserBody = {
    username: '',
    email: '',
    emailVerified: false,
    name: '',
    password: '',
    role: 'normal',
    active: true,
};

export function AdminUsers() {
    const authUser = $authUser.value!;
    const [users, setUsers] = useState<User[] | null>(null);
    const [editing, setEditing] = useState<User | 'new' | null>(null);
    const [form, setForm] = useState<UserBody>(EMPTY_FORM);
    const [report, setReport] = useState<Report | null>(null);
    const [submitting, setSubmitting] = useState(false);
    const [confirm, setConfirm] = useState<{ kind: 'delete' | 'mfa'; user: User } | null>(null);

    useEffect(() => {
        document.title = `PlaatAuth - ${t('admin.users.heading')}`;
        void listUsers().then(setUsers);
    }, []);

    function open(user: User | 'new') {
        setForm(
            user === 'new'
                ? EMPTY_FORM
                : {
                      username: user.username,
                      email: user.email,
                      emailVerified: user.emailVerified,
                      name: user.name,
                      password: '',
                      role: user.role,
                      active: user.active,
                  },
        );
        setReport(null);
        setEditing(user);
    }

    async function handleSubmit(e: SubmitEvent) {
        e.preventDefault();
        setSubmitting(true);
        const body = { ...form, password: form.password || undefined };
        const { data, report } =
            editing === 'new' ? await createUser(body) : await updateUser((editing as User).id, body);
        setSubmitting(false);
        if (!data) {
            setReport(report ?? {});
            return;
        }
        if (data.id === $authUser.value!.id) $authUser.value = data;
        setUsers((us) => (editing === 'new' ? [...(us ?? []), data] : us!.map((u) => (u.id === data.id ? data : u))));
        setEditing(null);
    }

    async function doConfirm() {
        if (!confirm) return;
        const { kind, user } = confirm;
        if (kind === 'delete' && (await deleteUser(user.id))) {
            setUsers((us) => us!.filter((u) => u.id !== user.id));
        }
        if (kind === 'mfa' && (await resetUserMfa(user.id))) {
            setUsers((us) => us!.map((u) => (u.id === user.id ? { ...u, mfaEnabled: false } : u)));
        }
        setConfirm(null);
    }

    const set = (patch: Partial<UserBody>) => setForm({ ...form, ...patch });
    const isSelf = editing !== 'new' && editing?.id === authUser.id;

    return (
        <AdminLayout>
            <Page size="wide">
                <div class="toolbar">
                    <PageTitle>{t('admin.users.heading')}</PageTitle>
                    <Button onClick={() => open('new')}>
                        <IconText>
                            <PlusIcon class="is-sm" />
                            {t('admin.users.create')}
                        </IconText>
                    </Button>
                </div>

                <Card clipped padded={false}>
                    {users === null && <LoadingText padded>{t('app.loading')}</LoadingText>}
                    {users && (
                        <Table>
                            <thead>
                                <tr>
                                    <th>{t('admin.users.col_name')}</th>
                                    <th class="col-hide-md">{t('admin.users.col_email')}</th>
                                    <th class="col-hide-sm">{t('admin.users.col_role')}</th>
                                    <th class="col-hide-lg">{t('admin.users.col_created')}</th>
                                    <th class="cell-actions">{t('admin.col_actions')}</th>
                                </tr>
                            </thead>
                            <tbody>
                                {users.map((user) => (
                                    <tr key={user.id}>
                                        <td>
                                            <div class="cell-name">
                                                <Avatar>{initials(user.name)}</Avatar>
                                                <span class="cell-name-text">{user.name}</span>
                                                <span class="has-text-subtle">{user.username}</span>
                                            </div>
                                        </td>
                                        <td class="col-hide-md has-text-muted">
                                            <IconText>
                                                {user.email}
                                                {!user.emailVerified && (
                                                    <Badge>{t('admin.users.email_not_verified')}</Badge>
                                                )}
                                            </IconText>
                                        </td>
                                        <td class="col-hide-sm">
                                            <IconText>
                                                <Badge accent={user.role === 'admin'}>
                                                    {t(`admin.users.role_${user.role}`)}
                                                </Badge>
                                                {!user.active && <Badge>{t('admin.users.disabled')}</Badge>}
                                                {user.mfaEnabled && <Badge>{t('admin.users.mfa')}</Badge>}
                                            </IconText>
                                        </td>
                                        <td class="col-hide-lg has-text-subtle">{formatDate(user.createdAt)}</td>
                                        <td>
                                            <div class="table-actions">
                                                {user.mfaEnabled && (
                                                    <SmallIconButton
                                                        onClick={() => setConfirm({ kind: 'mfa', user })}
                                                        title={t('admin.users.reset_mfa')}
                                                    >
                                                        <ShieldKeyIcon class="is-sm" />
                                                    </SmallIconButton>
                                                )}
                                                <SmallIconButton
                                                    onClick={() => open(user)}
                                                    title={t('admin.users.edit')}
                                                >
                                                    <PencilIcon class="is-sm" />
                                                </SmallIconButton>
                                                {user.id !== authUser.id && (
                                                    <SmallIconButton
                                                        onClick={() => setConfirm({ kind: 'delete', user })}
                                                        title={t('admin.users.delete')}
                                                        class="hover-danger"
                                                    >
                                                        <DeleteOutlineIcon class="is-sm" />
                                                    </SmallIconButton>
                                                )}
                                            </div>
                                        </td>
                                    </tr>
                                ))}
                            </tbody>
                        </Table>
                    )}
                </Card>
            </Page>

            {editing && (
                <Dialog
                    closeLabel={t('dialog.close')}
                    title={editing === 'new' ? t('admin.users.create') : t('admin.users.edit')}
                    onClose={() => setEditing(null)}
                >
                    <Form onSubmit={handleSubmit}>
                        <FormRow>
                            <FormField
                                id="username"
                                label={t('admin.users.username')}
                                error={errorText(report, 'username')}
                            >
                                <FormInput
                                    id="username"
                                    type="text"
                                    required
                                    maxLength={64}
                                    value={form.username}
                                    onInput={(e) => set({ username: (e.target as HTMLInputElement).value })}
                                />
                            </FormField>
                            <FormField id="name" label={t('admin.users.name')} error={errorText(report, 'name')}>
                                <FormInput
                                    id="name"
                                    type="text"
                                    required
                                    maxLength={128}
                                    value={form.name}
                                    onInput={(e) => set({ name: (e.target as HTMLInputElement).value })}
                                />
                            </FormField>
                        </FormRow>
                        <FormField id="email" label={t('admin.users.email')} error={errorText(report, 'email')}>
                            <FormInput
                                id="email"
                                type="email"
                                required
                                maxLength={255}
                                value={form.email}
                                onInput={(e) => {
                                    // A new address is not verified until the admin says so
                                    const email = (e.target as HTMLInputElement).value;
                                    const original = editing === 'new' ? null : editing.email;
                                    set({ email, emailVerified: form.emailVerified && email === original });
                                }}
                            />
                        </FormField>
                        <FormCheckbox
                            label={t('admin.users.email_verified')}
                            checked={form.emailVerified}
                            onChange={(e) => set({ emailVerified: (e.target as HTMLInputElement).checked })}
                        />
                        <FormField
                            id="password"
                            label={t('admin.users.password')}
                            error={errorText(report, 'password')}
                        >
                            <FormInput
                                id="password"
                                type="password"
                                maxLength={128}
                                autocomplete="new-password"
                                placeholder={
                                    editing === 'new'
                                        ? t('admin.users.password_optional')
                                        : t('admin.users.password_keep')
                                }
                                value={form.password}
                                onInput={(e) => set({ password: (e.target as HTMLInputElement).value })}
                            />
                        </FormField>
                        <FormField id="role" label={t('admin.users.role')} error={errorText(report, 'role')}>
                            <FormSelect
                                id="role"
                                disabled={isSelf}
                                value={form.role}
                                onChange={(e) => set({ role: (e.target as HTMLSelectElement).value as UserRole })}
                            >
                                <option value="normal">{t('admin.users.role_normal')}</option>
                                <option value="admin">{t('admin.users.role_admin')}</option>
                            </FormSelect>
                        </FormField>
                        <FormCheckbox
                            label={t('admin.users.active')}
                            disabled={isSelf}
                            checked={form.active}
                            onChange={(e) => set({ active: (e.target as HTMLInputElement).checked })}
                        />
                        <FormMessage type="error" message={report && t('form.errors_occurred')} />
                        <FormActions flush>
                            <SecondaryButton type="button" onClick={() => setEditing(null)}>
                                {t('dialog.cancel')}
                            </SecondaryButton>
                            <Button type="submit" disabled={submitting}>
                                <IconText>
                                    <ContentSaveIcon class="is-sm" />
                                    {t('admin.save')}
                                </IconText>
                            </Button>
                        </FormActions>
                    </Form>
                </Dialog>
            )}

            {confirm?.kind === 'delete' && (
                <ConfirmDialog
                    title={t('admin.users.delete')}
                    message={t('admin.users.confirm_delete')}
                    confirmLabel={t('admin.delete')}
                    cancelLabel={t('dialog.cancel')}
                    closeLabel={t('dialog.close')}
                    confirmText={confirm.user.username}
                    typeToConfirmLabel={(value) => t('dialog.type_to_confirm', value)}
                    onConfirm={doConfirm}
                    onClose={() => setConfirm(null)}
                />
            )}
            {confirm?.kind === 'mfa' && (
                <ConfirmDialog
                    title={t('admin.users.reset_mfa')}
                    message={t('admin.users.confirm_reset_mfa', confirm.user.name)}
                    confirmLabel={t('admin.users.reset_mfa')}
                    cancelLabel={t('dialog.cancel')}
                    closeLabel={t('dialog.close')}
                    onConfirm={doConfirm}
                    onClose={() => setConfirm(null)}
                />
            )}
        </AdminLayout>
    );
}
