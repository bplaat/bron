/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import {
    Button,
    Card,
    ConfirmDialog,
    ContentSaveIcon,
    DeleteOutlineIcon,
    Dialog,
    EmptyState,
    FolderOutlineIcon,
    Form,
    FormActions,
    FormField,
    FormInput,
    FormMessage,
    IconText,
    LoadingText,
    Page,
    PageTitle,
    PencilIcon,
    PlusIcon,
    SecondaryButton,
    SmallIconButton,
    Table,
} from 'plaatui';
import { useEffect, useState } from 'preact/hooks';
import { type Group, type GroupBody, type Report, type User } from '../../../src-gen/api.ts';
import { AdminLayout } from '../../components/admin-layout.tsx';
import { MemberPicker } from '../../components/member-picker.tsx';
import { createGroup, deleteGroup, listGroups, listUsers, updateGroup } from '../../services/admin.service.ts';
import { errorText, t } from '../../services/i18n.service.ts';

export function AdminGroups() {
    const [groups, setGroups] = useState<Group[] | null>(null);
    const [users, setUsers] = useState<User[]>([]);
    const [editing, setEditing] = useState<Group | 'new' | null>(null);
    const [form, setForm] = useState<GroupBody>({ name: '', userIds: [] });
    const [report, setReport] = useState<Report | null>(null);
    const [confirmDelete, setConfirmDelete] = useState<Group | null>(null);

    useEffect(() => {
        document.title = `PlaatAuth - ${t('admin.groups.heading')}`;
        void listGroups().then(setGroups);
        void listUsers().then(setUsers);
    }, []);

    function open(group: Group | 'new') {
        setForm(group === 'new' ? { name: '', userIds: [] } : { name: group.name, userIds: group.userIds });
        setReport(null);
        setEditing(group);
    }

    async function handleSubmit(e: SubmitEvent) {
        e.preventDefault();
        const { data, report } =
            editing === 'new' ? await createGroup(form) : await updateGroup((editing as Group).id, form);
        if (!data) {
            setReport(report ?? {});
            return;
        }
        setGroups((gs) => (editing === 'new' ? [...(gs ?? []), data] : gs!.map((g) => (g.id === data.id ? data : g))));
        setEditing(null);
    }

    async function doDelete() {
        if (confirmDelete && (await deleteGroup(confirmDelete.id))) {
            setGroups((gs) => gs!.filter((g) => g.id !== confirmDelete.id));
        }
        setConfirmDelete(null);
    }

    const userName = (id: string) => users.find((u) => u.id === id)?.username ?? id;

    return (
        <AdminLayout>
            <Page size="wide">
                <div class="toolbar">
                    <PageTitle>{t('admin.groups.heading')}</PageTitle>
                    <Button onClick={() => open('new')}>
                        <IconText>
                            <PlusIcon class="is-sm" />
                            {t('admin.groups.create')}
                        </IconText>
                    </Button>
                </div>

                {groups === null && <LoadingText initial>{t('app.loading')}</LoadingText>}
                {groups?.length === 0 && (
                    <EmptyState icon={<FolderOutlineIcon class="is-huge" />} message={t('admin.groups.empty')} />
                )}
                {groups && groups.length > 0 && (
                    <Card clipped padded={false}>
                        <Table>
                            <thead>
                                <tr>
                                    <th>{t('admin.groups.col_name')}</th>
                                    <th class="col-hide-sm">{t('admin.groups.col_members')}</th>
                                    <th class="cell-actions">{t('admin.col_actions')}</th>
                                </tr>
                            </thead>
                            <tbody>
                                {groups.map((group) => (
                                    <tr key={group.id}>
                                        <td class="cell-name-text">{group.name}</td>
                                        <td class="col-hide-sm has-text-muted">
                                            {group.userIds.map(userName).join(', ')}
                                        </td>
                                        <td>
                                            <div class="table-actions">
                                                <SmallIconButton
                                                    onClick={() => open(group)}
                                                    title={t('admin.groups.edit')}
                                                >
                                                    <PencilIcon class="is-sm" />
                                                </SmallIconButton>
                                                <SmallIconButton
                                                    onClick={() => setConfirmDelete(group)}
                                                    title={t('admin.groups.delete')}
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
                    </Card>
                )}
            </Page>

            {editing && (
                <Dialog
                    closeLabel={t('dialog.close')}
                    title={editing === 'new' ? t('admin.groups.create') : t('admin.groups.edit')}
                    onClose={() => setEditing(null)}
                >
                    <Form onSubmit={handleSubmit}>
                        <FormField id="name" label={t('admin.groups.name')} error={errorText(report, 'name')}>
                            <FormInput
                                id="name"
                                type="text"
                                required
                                maxLength={64}
                                value={form.name}
                                onInput={(e) => setForm({ ...form, name: (e.target as HTMLInputElement).value })}
                            />
                        </FormField>
                        <FormField id="members" label={t('admin.groups.members')} error={errorText(report, 'user_ids')}>
                            <MemberPicker
                                options={users.map((u) => ({ id: u.id, label: `${u.name} (${u.username})` }))}
                                selected={form.userIds}
                                empty={t('admin.no_users')}
                                onChange={(userIds) => setForm({ ...form, userIds })}
                            />
                        </FormField>
                        <FormMessage type="error" message={report && t('form.errors_occurred')} />
                        <FormActions flush>
                            <SecondaryButton type="button" onClick={() => setEditing(null)}>
                                {t('dialog.cancel')}
                            </SecondaryButton>
                            <Button type="submit">
                                <IconText>
                                    <ContentSaveIcon class="is-sm" />
                                    {t('admin.save')}
                                </IconText>
                            </Button>
                        </FormActions>
                    </Form>
                </Dialog>
            )}

            {confirmDelete && (
                <ConfirmDialog
                    title={t('admin.groups.delete')}
                    message={t('admin.groups.confirm_delete')}
                    confirmLabel={t('admin.delete')}
                    cancelLabel={t('dialog.cancel')}
                    closeLabel={t('dialog.close')}
                    confirmText={confirmDelete.name}
                    typeToConfirmLabel={(value) => t('dialog.type_to_confirm', value)}
                    onConfirm={doDelete}
                    onClose={() => setConfirmDelete(null)}
                />
            )}
        </AdminLayout>
    );
}
