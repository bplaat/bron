/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import {
    Chip,
    ChipGroup,
    EmptyState,
    EyeIcon,
    EyeOffIcon,
    Fab,
    IconButton,
    LoadingText,
    Page,
    PlusIcon,
    ShieldKeyIcon,
} from 'plaatui';
import { useEffect, useMemo, useRef, useState } from 'preact/hooks';
import { useLocation } from 'wouter-preact';
import { type Account, type Group } from '../../src-gen/api.ts';
import { AccountCard } from '../components/account-card.tsx';
import { AppLayout } from '../components/app-layout.tsx';
import {
    $hideCodes,
    $searchQuery,
    listAccounts,
    reorderAccounts,
    toggleHideCodes,
} from '../services/accounts.service.ts';
import { listGroups } from '../services/groups.service.ts';
import { t } from '../services/i18n.service.ts';
import '../components/account-card.css';
import './home.css';

export function Home() {
    const [, navigate] = useLocation();
    const [accounts, setAccounts] = useState<Account[] | null>(null);
    const [failed, setFailed] = useState(false);
    const [groups, setGroups] = useState<Group[]>([]);
    const [groupId, setGroupId] = useState<string | null>(null);
    const dragId = useRef<string | null>(null);
    const [draggingId, setDraggingId] = useState<string | null>(null);

    useEffect(() => {
        document.title = 'Plaat2FA';
        void listAccounts().then((accounts) => {
            setAccounts(accounts ?? []);
            setFailed(accounts === null);
        });
        void listGroups().then(setGroups);
    }, []);

    const query = $searchQuery.value.trim().toLowerCase();
    const visible = useMemo(
        () =>
            (accounts ?? []).filter(
                (account) =>
                    (groupId === null || account.groupId === groupId) &&
                    (query === '' ||
                        account.service.toLowerCase().includes(query) ||
                        account.account.toLowerCase().includes(query)),
            ),
        [accounts, groupId, query],
    );
    // Reordering only makes sense when the complete list is shown
    const canReorder = groupId === null && query === '' && visible.length > 1;

    async function handleDrop(targetId: string) {
        const fromId = dragId.current;
        dragId.current = null;
        setDraggingId(null);
        if (!accounts || !fromId || fromId === targetId) return;
        const previous = accounts;
        const reordered = [...accounts];
        const [moved] = reordered.splice(
            reordered.findIndex((a) => a.id === fromId),
            1,
        );
        reordered.splice(
            reordered.findIndex((a) => a.id === targetId),
            0,
            moved,
        );
        setAccounts(reordered);
        if (!(await reorderAccounts(reordered.map((a) => a.id)))) setAccounts(previous);
    }

    return (
        <AppLayout showSearch>
            <Page>
                <div class="home-toolbar">
                    {groups.length > 0 ? (
                        <ChipGroup>
                            <Chip active={groupId === null} onClick={() => setGroupId(null)}>
                                {t('home.all')}
                            </Chip>
                            {groups.map((group) => (
                                <Chip key={group.id} active={groupId === group.id} onClick={() => setGroupId(group.id)}>
                                    {group.name}
                                </Chip>
                            ))}
                        </ChipGroup>
                    ) : (
                        <div />
                    )}
                    <IconButton
                        onClick={toggleHideCodes}
                        title={$hideCodes.value ? t('home.show_codes') : t('home.hide_codes')}
                        class="has-text-muted"
                    >
                        {$hideCodes.value ? <EyeIcon class="is-md" /> : <EyeOffIcon class="is-md" />}
                    </IconButton>
                </div>

                {accounts === null && <LoadingText initial>{t('home.loading')}</LoadingText>}

                {accounts !== null && visible.length === 0 && (
                    <EmptyState
                        icon={<ShieldKeyIcon class="is-huge" />}
                        message={
                            failed
                                ? t('app.load_error')
                                : query
                                  ? t('home.empty_search')
                                  : groupId !== null
                                    ? t('home.empty_group')
                                    : t('home.empty')
                        }
                    />
                )}

                {visible.length > 0 && (
                    <div class="account-grid" title={canReorder ? t('home.drag_hint') : undefined}>
                        {visible.map((account) => (
                            <div
                                key={account.id}
                                class={
                                    draggingId === account.id ? 'account-grid-item is-dragging' : 'account-grid-item'
                                }
                                draggable={canReorder}
                                onDragStart={(event) => {
                                    dragId.current = account.id;
                                    setDraggingId(account.id);
                                    event.dataTransfer?.setData('text/plain', account.id);
                                }}
                                onDragOver={(event) => canReorder && event.preventDefault()}
                                onDragEnd={() => setDraggingId(null)}
                                onDrop={(event) => {
                                    event.preventDefault();
                                    void handleDrop(account.id);
                                }}
                            >
                                <AccountCard
                                    account={account}
                                    hidden={$hideCodes.value}
                                    onEdit={() => navigate(`/accounts/${account.id}`)}
                                />
                            </div>
                        ))}
                    </div>
                )}
            </Page>

            <Fab onClick={() => navigate('/accounts/create')} title={t('home.create')}>
                <PlusIcon class="is-xl" />
            </Fab>
        </AppLayout>
    );
}
