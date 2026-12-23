/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import {
    CogIcon,
    DropdownDivider,
    DropdownItem,
    lastNameInitial,
    LogoutIcon,
    Navbar,
    NavbarBrand,
    NavbarSearch,
    NavbarSpacer,
    NavbarUserMenu,
    SearchInput,
    SecurityIcon,
} from 'plaatui';
import { useEffect } from 'preact/hooks';
import { useLocation } from 'wouter-preact';
import { $authUser, logout } from '../services/auth.service.ts';
import { t } from '../services/i18n.service.ts';
import { $searchQuery } from '../services/notes.service.ts';

export function PlaatNotesNavbar({ showSearch = false }: { showSearch?: boolean }) {
    const user = $authUser.value;
    const [, navigate] = useLocation();

    useEffect(() => {
        if (!showSearch) $searchQuery.value = '';
    }, [showSearch]);

    async function handleLogout() {
        await logout();
        navigate('/auth/login');
    }

    return (
        <Navbar>
            <NavbarBrand
                href="/"
                image="/assets/icon.svg"
                name="PlaatNotes"
                onClick={(event) => {
                    event.preventDefault();
                    navigate('/');
                }}
            />

            {showSearch && (
                <NavbarSearch>
                    <SearchInput
                        value={$searchQuery.value}
                        onInput={(v) => ($searchQuery.value = v)}
                        onClear={() => ($searchQuery.value = '')}
                        clearLabel={t('nav.clear_search')}
                        placeholder={t('nav.search')}
                    />
                </NavbarSearch>
            )}

            <NavbarSpacer />

            {user && (
                <NavbarUserMenu
                    name={`${user.firstName} ${user.lastName}`}
                    initials={user.firstName[0].toUpperCase() + lastNameInitial(user.lastName)}
                >
                    {user.role === 'admin' && (
                        <DropdownItem onClick={() => navigate('/admin/users')}>
                            <SecurityIcon class="is-sm" />
                            {t('nav.admin')}
                        </DropdownItem>
                    )}
                    <DropdownItem onClick={() => navigate('/settings')}>
                        <CogIcon class="is-sm" />
                        {t('nav.settings')}
                    </DropdownItem>
                    <DropdownDivider />
                    <DropdownItem onClick={handleLogout}>
                        <LogoutIcon class="is-sm" />
                        {t('nav.logout')}
                    </DropdownItem>
                </NavbarUserMenu>
            )}
        </Navbar>
    );
}
