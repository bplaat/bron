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
    FormField,
    FormInput,
    FormMessage,
    FormRow,
    FormSelect,
    IconText,
    lastNameInitial,
    LoadingText,
    LoginIcon,
    Page,
    PageTitle,
    PencilIcon,
    PlusIcon,
    SecondaryButton,
    SmallIconButton,
    Table,
    useInfiniteScroll,
} from 'plaatui';
import { useEffect, useState } from 'preact/hooks';
import { useLocation } from 'wouter-preact';
import { type Report, type User, type UserRole, type UserUpdateBody } from '../../../src-gen/api.ts';
import { AdminLayout } from '../../components/admin-layout.tsx';
import { $authConfig, $authUser, loginAsUser } from '../../services/auth.service.ts';
import { errorText, formatDate, t } from '../../services/i18n.service.ts';
import { createUser, deleteUser, listUsers, updateUser } from '../../services/users.service.ts';

type DialogMode = { kind: 'create' } | { kind: 'edit'; user: User };

interface UserFormState {
    firstName: string;
    lastName: string;
    email: string;
    password: string;
    role: UserRole;
}

function emptyForm(): UserFormState {
    return { firstName: '', lastName: '', email: '', password: '', role: 'normal' };
}

function formFromUser(user: User): UserFormState {
    return { firstName: user.firstName, lastName: user.lastName, email: user.email, password: '', role: user.role };
}

export function AdminUsers() {
    const [, navigate] = useLocation();
    const authUser = $authUser.value;
    const { passwordEnabled, oidcName, oidcRolesSynced } = $authConfig.value;
    const { items: users, loading, hasMore, sentinelRef, setItems: setUsers } = useInfiniteScroll(listUsers);
    const [dialog, setDialog] = useState<DialogMode | null>(null);
    const [form, setForm] = useState<UserFormState>(emptyForm());
    const [submitting, setSubmitting] = useState(false);
    const [confirmDelete, setConfirmDelete] = useState<User | null>(null);
    const [confirmLoginAs, setConfirmLoginAs] = useState<User | null>(null);
    const [report, setReport] = useState<Report | null>(null);

    useEffect(() => {
        document.title = `PlaatNotes - ${t('admin.users.heading')}`;
    }, []);

    useEffect(() => {
        if (authUser && authUser.role !== 'admin') navigate('/');
    }, [authUser]);

    if (!authUser || authUser.role !== 'admin') return null;

    function openCreate() {
        setForm(emptyForm());
        setReport(null);
        setDialog({ kind: 'create' });
    }

    function openEdit(user: User) {
        setForm(formFromUser(user));
        setReport(null);
        setDialog({ kind: 'edit', user });
    }

    function closeDialog() {
        setDialog(null);
        setReport(null);
        setSubmitting(false);
    }

    async function handleSubmit(e: SubmitEvent) {
        e.preventDefault();
        setSubmitting(true);
        setReport(null);
        if (dialog!.kind === 'create') {
            const { data: created, report: r } = await createUser({ ...form, password: form.password || undefined });
            if (created) {
                setUsers((us) => [...us, created]);
                closeDialog();
            } else {
                setReport(r);
            }
        } else {
            const target = (dialog as { kind: 'edit'; user: User }).user;
            const { data: updated, report: r } = await updateUser(target.id, {
                firstName: form.firstName,
                lastName: form.lastName,
                email: form.email,
                password: form.password || undefined,
                theme: target.theme,
                language: target.language,
                role: form.role,
            } satisfies UserUpdateBody);
            if (updated) {
                setUsers((us) => us.map((u) => (u.id === updated.id ? updated : u)));
                if (updated.id === authUser!.id) $authUser.value = updated;
                closeDialog();
            } else {
                setReport(r);
            }
        }
        setSubmitting(false);
    }

    function handleDelete(user: User) {
        setConfirmDelete(user);
    }

    async function doDelete() {
        if (!confirmDelete) return;
        const ok = await deleteUser(confirmDelete.id);
        if (ok) setUsers((us) => us.filter((u) => u.id !== confirmDelete.id));
        setConfirmDelete(null);
    }

    async function doLoginAs() {
        if (!confirmLoginAs) return;
        const ok = await loginAsUser(confirmLoginAs.id);
        setConfirmLoginAs(null);
        if (ok) navigate('/');
    }

    const isCreate = dialog?.kind === 'create';
    // The role of a linked user comes from the OIDC provider groups when roles are synced
    const roleSynced = oidcRolesSynced && dialog?.kind === 'edit' && dialog.user.oidcLinked;

    return (
        <AdminLayout>
            <Page size="wide">
                <div class="toolbar">
                    <PageTitle>{t('admin.users.heading')}</PageTitle>
                    <Button onClick={openCreate}>
                        <IconText>
                            <PlusIcon class="is-sm" />
                            {t('admin.users.create_user')}
                        </IconText>
                    </Button>
                </div>

                <Card clipped padded={false}>
                    {loading && users.length === 0 && <LoadingText padded>{t('admin.users.loading')}</LoadingText>}
                    {!loading && users.length === 0 && <LoadingText padded>{t('admin.users.empty')}</LoadingText>}
                    {users.length > 0 && (
                        <Table>
                            <thead>
                                <tr>
                                    <th>{t('admin.users.col_name')}</th>
                                    <th class="col-hide-md">{t('admin.users.col_email')}</th>
                                    <th class="col-hide-sm">{t('admin.users.col_role')}</th>
                                    <th class="col-hide-lg">{t('admin.users.col_created')}</th>
                                    <th class="cell-actions">{t('admin.users.col_actions')}</th>
                                </tr>
                            </thead>
                            <tbody>
                                {users.map((user) => (
                                    <tr key={user.id}>
                                        <td>
                                            <div class="cell-name">
                                                <Avatar>
                                                    {user.firstName[0].toUpperCase()}
                                                    {lastNameInitial(user.lastName)}
                                                </Avatar>
                                                <span class="cell-name-text">
                                                    {user.firstName} {user.lastName}
                                                </span>
                                            </div>
                                        </td>
                                        <td class="col-hide-md has-text-muted">{user.email}</td>
                                        <td class="col-hide-sm">
                                            <Badge accent={user.role === 'admin'}>
                                                {user.role === 'admin'
                                                    ? t('admin.users.role_admin')
                                                    : t('admin.users.role_normal')}
                                            </Badge>
                                        </td>
                                        <td class="col-hide-lg has-text-subtle">{formatDate(user.createdAt)}</td>
                                        <td>
                                            <div class="table-actions">
                                                {user.id !== authUser.id && (
                                                    <SmallIconButton
                                                        onClick={() => setConfirmLoginAs(user)}
                                                        title={t('admin.users.login_as')}
                                                    >
                                                        <LoginIcon class="is-sm" />
                                                    </SmallIconButton>
                                                )}
                                                <SmallIconButton
                                                    onClick={() => openEdit(user)}
                                                    title={t('admin.users.edit_user')}
                                                >
                                                    <PencilIcon class="is-sm" />
                                                </SmallIconButton>
                                                <SmallIconButton
                                                    onClick={() => handleDelete(user)}
                                                    title={t('admin.users.delete_user')}
                                                    class="hover-danger"
                                                >
                                                    <DeleteOutlineIcon class="is-sm" />
                                                </SmallIconButton>
                                            </div>
                                        </td>
                                    </tr>
                                ))}
                            </tbody>
                        </Table>
                    )}

                    {hasMore && <div ref={sentinelRef} class="sentinel" />}
                    {loading && users.length > 0 && <LoadingText>{t('admin.users.loading')}</LoadingText>}
                </Card>
            </Page>

            {dialog && (
                <Dialog
                    closeLabel={t('dialog.close')}
                    title={isCreate ? t('admin.users.create_user') : t('admin.users.edit_user')}
                    onClose={closeDialog}
                >
                    <Form onSubmit={handleSubmit}>
                        <FormRow>
                            <FormField
                                id="firstName"
                                label={t('admin.users.first_name')}
                                error={errorText(report, 'first_name')}
                            >
                                <FormInput
                                    id="firstName"
                                    type="text"
                                    required
                                    value={form.firstName}
                                    onInput={(e) =>
                                        setForm({ ...form, firstName: (e.target as HTMLInputElement).value })
                                    }
                                />
                            </FormField>
                            <FormField
                                id="lastName"
                                label={t('admin.users.last_name')}
                                error={errorText(report, 'last_name')}
                            >
                                <FormInput
                                    id="lastName"
                                    type="text"
                                    required
                                    value={form.lastName}
                                    onInput={(e) =>
                                        setForm({ ...form, lastName: (e.target as HTMLInputElement).value })
                                    }
                                />
                            </FormField>
                        </FormRow>

                        <FormField id="email" label={t('admin.users.email')} error={errorText(report, 'email')}>
                            <FormInput
                                id="email"
                                type="email"
                                required
                                value={form.email}
                                onInput={(e) => setForm({ ...form, email: (e.target as HTMLInputElement).value })}
                            />
                        </FormField>

                        {passwordEnabled && (
                            <FormField
                                id="password"
                                label={t('admin.users.password')}
                                error={errorText(report, 'password')}
                            >
                                <FormInput
                                    id="password"
                                    type="password"
                                    autocomplete="new-password"
                                    required={isCreate && !oidcName}
                                    placeholder={
                                        isCreate
                                            ? oidcName
                                                ? t('admin.users.password_optional')
                                                : ''
                                            : t('admin.users.password_keep')
                                    }
                                    value={form.password}
                                    onInput={(e) =>
                                        setForm({ ...form, password: (e.target as HTMLInputElement).value })
                                    }
                                />
                            </FormField>
                        )}

                        <FormField id="role" label={t('admin.users.role')} error={errorText(report, 'role')}>
                            <FormSelect
                                id="role"
                                disabled={roleSynced}
                                value={form.role}
                                onChange={(e) =>
                                    setForm({ ...form, role: (e.target as HTMLSelectElement).value as UserRole })
                                }
                            >
                                <option value="normal">{t('admin.users.role_normal')}</option>
                                <option value="admin">{t('admin.users.role_admin')}</option>
                            </FormSelect>
                            {roleSynced && <p class="help">{t('admin.users.role_synced', oidcName ?? '')}</p>}
                        </FormField>

                        <FormMessage type="error" message={report && t('form.errors_occurred')} />
                        <FormActions flush>
                            <SecondaryButton type="button" onClick={closeDialog}>
                                {t('dialog.cancel')}
                            </SecondaryButton>
                            <Button type="submit" disabled={submitting}>
                                <IconText>
                                    {isCreate ? <PlusIcon class="is-sm" /> : <ContentSaveIcon class="is-sm" />}
                                    {submitting
                                        ? isCreate
                                            ? t('admin.users.creating')
                                            : t('admin.users.saving')
                                        : isCreate
                                          ? t('admin.users.create')
                                          : t('admin.users.save')}
                                </IconText>
                            </Button>
                        </FormActions>
                    </Form>
                </Dialog>
            )}

            {confirmDelete && (
                <ConfirmDialog
                    title={t('admin.users.delete_user')}
                    message={t('admin.users.confirm_delete')}
                    confirmLabel={t('admin.users.delete')}
                    cancelLabel={t('dialog.cancel')}
                    closeLabel={t('dialog.close')}
                    confirmText={confirmDelete.email}
                    typeToConfirmLabel={(value) => t('dialog.type_to_confirm', value)}
                    onConfirm={doDelete}
                    onClose={() => setConfirmDelete(null)}
                />
            )}

            {confirmLoginAs && (
                <ConfirmDialog
                    title={t('admin.users.login_as')}
                    cancelLabel={t('dialog.cancel')}
                    closeLabel={t('dialog.close')}
                    message={t(
                        'admin.users.confirm_login_as',
                        `${confirmLoginAs.firstName} ${confirmLoginAs.lastName}`,
                    )}
                    confirmLabel={t('admin.users.login_as')}
                    danger={false}
                    icon={<LoginIcon class="is-sm" />}
                    onConfirm={doLoginAs}
                    onClose={() => setConfirmLoginAs(null)}
                />
            )}
        </AdminLayout>
    );
}
