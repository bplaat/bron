/*
 * Copyright (c) 2026-2027 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { useSignal } from '@preact/signals';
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
    LoadingText,
    LoginIcon,
    Page,
    PageTitle,
    PencilIcon,
    PlusIcon,
    type Report,
    SecondaryButton,
    SmallIconButton,
    Table,
    useInfiniteScroll,
    userInitials,
    useTitle,
} from 'plaatui';
import { useEffect } from 'preact/hooks';
import { useLocation } from 'wouter-preact';
import { $authConfig, $authUser, loginAsUser } from '../auth.ts';
import { accountConfig } from '../config.ts';
import { type User, type UserBody } from '../types.ts';
import { createUser, deleteUser, listUsers, updateUser } from '../users.ts';

const EMPTY_FORM: Required<UserBody> = { firstName: '', lastName: '', email: '', password: '', role: 'normal' };

export function UsersPage() {
    const { t, errorText, formatDate } = accountConfig().i18n;
    const [, navigate] = useLocation();
    const authUser = $authUser.value;
    const { passwordEnabled, oidcName, oidcRolesSynced } = $authConfig.value;
    const { items: users, loading, hasMore, sentinelRef, setItems: setUsers } = useInfiniteScroll(listUsers);
    // The dialog edits a user, or creates one with null
    const editing = useSignal<User | null | undefined>(undefined);
    const form = useSignal(EMPTY_FORM);
    const submitting = useSignal(false);
    const report = useSignal<Report | null>(null);
    const confirmDelete = useSignal<User | null>(null);
    const confirmLoginAs = useSignal<User | null>(null);
    useTitle(t('admin.users.heading'));

    useEffect(() => {
        if (authUser && authUser.role !== 'admin') navigate('/');
    }, [authUser]);

    if (!authUser || authUser.role !== 'admin') return null;

    // Props of a form field that edits the form
    function field(key: keyof UserBody) {
        return {
            value: form.value[key],
            onInput: (event: Event) => {
                form.value = { ...form.value, [key]: (event.currentTarget as HTMLInputElement).value };
            },
        };
    }

    function openDialog(user: User | null) {
        form.value = user
            ? { firstName: user.firstName, lastName: user.lastName, email: user.email, password: '', role: user.role }
            : EMPTY_FORM;
        report.value = null;
        submitting.value = false;
        editing.value = user;
    }

    async function handleSubmit(event: SubmitEvent) {
        event.preventDefault();
        const target = editing.value;
        const body = { ...form.value, password: form.value.password || undefined };
        submitting.value = true;
        report.value = null;
        const result = target
            ? await updateUser(target.id, { ...body, theme: target.theme, language: target.language })
            : await createUser(body);
        submitting.value = false;
        const saved = result.data;
        if (!saved) {
            report.value = result.report;
            return;
        }
        if (target) {
            setUsers((users) => users.map((user) => (user.id === saved.id ? saved : user)));
            if (saved.id === authUser!.id) $authUser.value = saved;
        } else {
            setUsers((users) => [...users, saved]);
        }
        editing.value = undefined;
    }

    async function doDelete() {
        const user = confirmDelete.value;
        if (!user) return;
        if (await deleteUser(user.id)) setUsers((users) => users.filter((other) => other.id !== user.id));
        confirmDelete.value = null;
    }

    async function doLoginAs() {
        const user = confirmLoginAs.value;
        if (!user) return;
        const ok = await loginAsUser(user.id);
        confirmLoginAs.value = null;
        if (ok) navigate('/');
    }

    const dialogUser = editing.value;
    const isCreate = dialogUser === null;
    // The role of a linked user comes from the OIDC provider groups when roles are synced
    const roleSynced = oidcRolesSynced && !!dialogUser?.oidcLinked;

    return (
        <Page size="wide">
            <div class="toolbar">
                <PageTitle>{t('admin.users.heading')}</PageTitle>
                <Button onClick={() => openDialog(null)}>
                    <IconText>
                        <PlusIcon class="is-sm" />
                        {t('admin.users.create_user')}
                    </IconText>
                </Button>
            </div>

            <Card clipped padded={false}>
                {users.length === 0 && (
                    <LoadingText padded>{t(loading ? 'admin.users.loading' : 'admin.users.empty')}</LoadingText>
                )}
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
                                            <Avatar>{userInitials(user.firstName, user.lastName)}</Avatar>
                                            <span class="cell-name-text">
                                                {user.firstName} {user.lastName}
                                            </span>
                                        </div>
                                    </td>
                                    <td class="col-hide-md has-text-muted">{user.email}</td>
                                    <td class="col-hide-sm">
                                        <Badge accent={user.role === 'admin'}>
                                            {t(
                                                user.role === 'admin'
                                                    ? 'admin.users.role_admin'
                                                    : 'admin.users.role_normal',
                                            )}
                                        </Badge>
                                    </td>
                                    <td class="col-hide-lg has-text-subtle">{formatDate(user.createdAt)}</td>
                                    <td>
                                        <div class="table-actions">
                                            {user.id !== authUser.id && (
                                                <SmallIconButton
                                                    onClick={() => (confirmLoginAs.value = user)}
                                                    title={t('admin.users.login_as')}
                                                >
                                                    <LoginIcon class="is-sm" />
                                                </SmallIconButton>
                                            )}
                                            <SmallIconButton
                                                onClick={() => openDialog(user)}
                                                title={t('admin.users.edit_user')}
                                            >
                                                <PencilIcon class="is-sm" />
                                            </SmallIconButton>
                                            <SmallIconButton
                                                onClick={() => (confirmDelete.value = user)}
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

            {dialogUser !== undefined && (
                <Dialog
                    closeLabel={t('dialog.close')}
                    title={t(isCreate ? 'admin.users.create_user' : 'admin.users.edit_user')}
                    onClose={() => (editing.value = undefined)}
                >
                    <Form onSubmit={handleSubmit}>
                        <FormRow>
                            <FormField
                                id="firstName"
                                label={t('admin.users.first_name')}
                                error={errorText(report.value, 'first_name')}
                            >
                                <FormInput id="firstName" type="text" required {...field('firstName')} />
                            </FormField>
                            <FormField
                                id="lastName"
                                label={t('admin.users.last_name')}
                                error={errorText(report.value, 'last_name')}
                            >
                                <FormInput id="lastName" type="text" required {...field('lastName')} />
                            </FormField>
                        </FormRow>

                        <FormField id="email" label={t('admin.users.email')} error={errorText(report.value, 'email')}>
                            <FormInput id="email" type="email" required {...field('email')} />
                        </FormField>

                        {passwordEnabled && (
                            <FormField
                                id="password"
                                label={t('admin.users.password')}
                                error={errorText(report.value, 'password')}
                            >
                                <FormInput
                                    id="password"
                                    type="password"
                                    autocomplete="new-password"
                                    required={isCreate && !oidcName}
                                    placeholder={
                                        !isCreate
                                            ? t('admin.users.password_keep')
                                            : oidcName
                                              ? t('admin.users.password_optional')
                                              : ''
                                    }
                                    {...field('password')}
                                />
                            </FormField>
                        )}

                        <FormField id="role" label={t('admin.users.role')} error={errorText(report.value, 'role')}>
                            <FormSelect id="role" disabled={roleSynced} {...field('role')}>
                                <option value="normal">{t('admin.users.role_normal')}</option>
                                <option value="admin">{t('admin.users.role_admin')}</option>
                            </FormSelect>
                            {roleSynced && <p class="help">{t('admin.users.role_synced', oidcName ?? '')}</p>}
                        </FormField>

                        <FormMessage type="error" message={report.value && t('form.errors_occurred')} />
                        <FormActions flush>
                            <SecondaryButton type="button" onClick={() => (editing.value = undefined)}>
                                {t('dialog.cancel')}
                            </SecondaryButton>
                            <Button type="submit" disabled={submitting.value}>
                                <IconText>
                                    {isCreate ? <PlusIcon class="is-sm" /> : <ContentSaveIcon class="is-sm" />}
                                    {t(
                                        isCreate
                                            ? submitting.value
                                                ? 'admin.users.creating'
                                                : 'admin.users.create'
                                            : submitting.value
                                              ? 'admin.users.saving'
                                              : 'admin.users.save',
                                    )}
                                </IconText>
                            </Button>
                        </FormActions>
                    </Form>
                </Dialog>
            )}

            {confirmDelete.value && (
                <ConfirmDialog
                    title={t('admin.users.delete_user')}
                    message={t('admin.users.confirm_delete')}
                    confirmLabel={t('admin.users.delete')}
                    cancelLabel={t('dialog.cancel')}
                    closeLabel={t('dialog.close')}
                    confirmText={confirmDelete.value.email}
                    typeToConfirmLabel={(value) => t('dialog.type_to_confirm', value)}
                    onConfirm={doDelete}
                    onClose={() => (confirmDelete.value = null)}
                />
            )}

            {confirmLoginAs.value && (
                <ConfirmDialog
                    title={t('admin.users.login_as')}
                    cancelLabel={t('dialog.cancel')}
                    closeLabel={t('dialog.close')}
                    message={t(
                        'admin.users.confirm_login_as',
                        `${confirmLoginAs.value.firstName} ${confirmLoginAs.value.lastName}`,
                    )}
                    confirmLabel={t('admin.users.login_as')}
                    danger={false}
                    icon={<LoginIcon class="is-sm" />}
                    onConfirm={doLoginAs}
                    onClose={() => (confirmLoginAs.value = null)}
                />
            )}
        </Page>
    );
}
