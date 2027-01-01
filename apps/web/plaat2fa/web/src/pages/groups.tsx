/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import {
    Button,
    Card,
    CardDescription,
    CheckIcon,
    ChevronDownIcon,
    ChevronUpIcon,
    ConfirmDialog,
    DeleteOutlineIcon,
    EmptyState,
    FolderOutlineIcon,
    Form,
    FormInput,
    LoadingText,
    Page,
    PageTitle,
    PencilIcon,
    PlusIcon,
    SmallIconButton,
    useLoad,
    useTitle,
} from 'plaatui';
import { useEffect, useState } from 'preact/hooks';
import { type Account, type Group } from '../../src-gen/api.ts';
import { AppLayout } from '../components/app-layout.tsx';
import { listAccounts } from '../services/accounts.service.ts';
import { createGroup, deleteGroup, listGroups, renameGroup, reorderGroups } from '../services/groups.service.ts';
import { t } from '../services/i18n.service.ts';
import './groups.css';

export function GroupsPage() {
    const groups = useLoad<Group[] | null>(listGroups, null);
    const [accounts, setAccounts] = useState<Account[]>([]);
    const [name, setName] = useState('');
    const [editingId, setEditingId] = useState<string | null>(null);
    const [editName, setEditName] = useState('');
    const [deleting, setDeleting] = useState<Group | null>(null);

    useTitle(t('page.groups'));

    useEffect(() => {
        void listAccounts().then((accounts) => setAccounts(accounts ?? []));
    }, []);

    async function handleCreate(event: SubmitEvent) {
        event.preventDefault();
        const { data } = await createGroup(name);
        if (!data) return;
        groups.value = [...(groups.value ?? []), data];
        setName('');
    }

    async function handleRename(event: SubmitEvent, group: Group) {
        event.preventDefault();
        const { data } = await renameGroup(group.id, editName);
        if (!data) return;
        groups.value = groups.value!.map((g) => (g.id === data.id ? data : g));
        setEditingId(null);
    }

    async function handleMove(index: number, offset: number) {
        const previous = groups.value!;
        const reordered = [...previous];
        [reordered[index], reordered[index + offset]] = [reordered[index + offset], reordered[index]];
        groups.value = reordered;
        if (!(await reorderGroups(reordered.map((g) => g.id)))) groups.value = previous;
    }

    async function handleDelete() {
        const group = deleting!;
        setDeleting(null);
        if (await deleteGroup(group.id)) groups.value = groups.value!.filter((g) => g.id !== group.id);
    }

    return (
        <AppLayout>
            <Page size="narrow">
                <PageTitle>{t('groups.heading')}</PageTitle>
                <CardDescription>{t('groups.desc')}</CardDescription>

                <Form onSubmit={handleCreate} class="group-create">
                    <FormInput
                        type="text"
                        required
                        maxLength={100}
                        aria-label={t('groups.name')}
                        placeholder={t('groups.name_placeholder')}
                        value={name}
                        onInput={(e) => setName((e.target as HTMLInputElement).value)}
                    />
                    <Button type="submit" disabled={!name.trim()}>
                        <PlusIcon class="is-sm" />
                        {t('groups.create')}
                    </Button>
                </Form>

                {groups.value === null && <LoadingText initial>{t('app.loading')}</LoadingText>}
                {groups.value?.length === 0 && (
                    <EmptyState icon={<FolderOutlineIcon class="is-huge" />} message={t('groups.empty')} />
                )}
                {groups.value && groups.value.length > 0 && (
                    <Card padded={false} clipped>
                        <ul class="group-list">
                            {groups.value.map((group, index) => (
                                <li key={group.id} class="group-item">
                                    <FolderOutlineIcon class="is-md has-text-muted" />
                                    {editingId === group.id ? (
                                        <form class="group-item-edit" onSubmit={(e) => handleRename(e, group)}>
                                            <FormInput
                                                type="text"
                                                required
                                                maxLength={100}
                                                autoFocus
                                                aria-label={t('groups.name')}
                                                value={editName}
                                                onInput={(e) => setEditName((e.target as HTMLInputElement).value)}
                                                onKeyDown={(e) => e.key === 'Escape' && setEditingId(null)}
                                            />
                                            <SmallIconButton type="submit" title={t('groups.save')}>
                                                <CheckIcon class="is-sm" />
                                            </SmallIconButton>
                                        </form>
                                    ) : (
                                        <span class="group-item-info">
                                            <span class="group-item-name">{group.name}</span>
                                            <span class="group-item-count">
                                                {t(
                                                    'groups.accounts',
                                                    String(accounts.filter((a) => a.groupId === group.id).length),
                                                )}
                                            </span>
                                        </span>
                                    )}
                                    <span class="group-item-actions">
                                        <SmallIconButton
                                            disabled={index === 0}
                                            onClick={() => handleMove(index, -1)}
                                            title={t('groups.move_up', group.name)}
                                        >
                                            <ChevronUpIcon class="is-sm" />
                                        </SmallIconButton>
                                        <SmallIconButton
                                            disabled={index === groups.value!.length - 1}
                                            onClick={() => handleMove(index, 1)}
                                            title={t('groups.move_down', group.name)}
                                        >
                                            <ChevronDownIcon class="is-sm" />
                                        </SmallIconButton>
                                        <SmallIconButton
                                            onClick={() => {
                                                setEditingId(group.id);
                                                setEditName(group.name);
                                            }}
                                            title={t('groups.rename', group.name)}
                                        >
                                            <PencilIcon class="is-sm" />
                                        </SmallIconButton>
                                        <SmallIconButton
                                            onClick={() => setDeleting(group)}
                                            title={t('groups.delete', group.name)}
                                        >
                                            <DeleteOutlineIcon class="is-sm" />
                                        </SmallIconButton>
                                    </span>
                                </li>
                            ))}
                        </ul>
                    </Card>
                )}
            </Page>

            {deleting && (
                <ConfirmDialog
                    title={t('groups.delete', deleting.name)}
                    message={t('groups.confirm_delete', deleting.name)}
                    confirmLabel={t('admin.users.delete')}
                    cancelLabel={t('dialog.cancel')}
                    closeLabel={t('dialog.close')}
                    onConfirm={handleDelete}
                    onClose={() => setDeleting(null)}
                />
            )}
        </AppLayout>
    );
}
