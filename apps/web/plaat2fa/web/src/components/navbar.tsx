/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import {
    Avatar,
    CogIcon,
    DropdownDivider,
    DropdownItem,
    DropdownMenu,
    LogoutIcon,
    Navbar,
    NavbarBrand,
    NavbarMenu,
    NavbarSearch,
    NavbarSpacer,
    NavbarUserButton,
    NavbarUserName,
    SearchInput,
    SecurityIcon,
    useClickOutside,
} from 'plaatui';
import { useEffect, useState } from 'preact/hooks';
import { useLocation } from 'wouter-preact';
import { $searchQuery } from '../services/accounts.service.ts';
import { $authUser, logout } from '../services/auth.service.ts';
import { t } from '../services/i18n.service.ts';
import { lastNameInitial } from '../utils.ts';

export function Plaat2faNavbar({ showSearch = false }: { showSearch?: boolean }) {
    const user = $authUser.value;
    const [dropdownOpen, setDropdownOpen] = useState(false);
    const dropdownRef = useClickOutside<HTMLDivElement>(dropdownOpen, () => setDropdownOpen(false));
    const [, navigate] = useLocation();

    useEffect(() => {
        if (!showSearch) $searchQuery.value = '';
    }, [showSearch]);

    async function handleLogout() {
        setDropdownOpen(false);
        await logout();
        navigate('/auth/login');
    }

    return (
        <Navbar>
            <NavbarBrand
                href="/"
                image="/assets/icon.svg"
                name="Plaat2FA"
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
                        placeholder={t('nav.search')}
                    />
                </NavbarSearch>
            )}

            <NavbarSpacer />

            {user && (
                <NavbarMenu ref={dropdownRef}>
                    <NavbarUserButton onClick={() => setDropdownOpen(!dropdownOpen)}>
                        <Avatar>
                            {user.firstName[0].toUpperCase()}
                            {lastNameInitial(user.lastName)}
                        </Avatar>
                        <NavbarUserName>
                            {user.firstName} {user.lastName}
                        </NavbarUserName>
                    </NavbarUserButton>

                    {dropdownOpen && (
                        <DropdownMenu>
                            {user.role === 'admin' && (
                                <DropdownItem
                                    onClick={() => {
                                        setDropdownOpen(false);
                                        navigate('/admin/users');
                                    }}
                                >
                                    <SecurityIcon class="is-sm" />
                                    {t('nav.admin')}
                                </DropdownItem>
                            )}
                            <DropdownItem
                                onClick={() => {
                                    setDropdownOpen(false);
                                    navigate('/settings');
                                }}
                            >
                                <CogIcon class="is-sm" />
                                {t('nav.settings')}
                            </DropdownItem>
                            <DropdownDivider />
                            <DropdownItem onClick={handleLogout}>
                                <LogoutIcon class="is-sm" />
                                {t('nav.logout')}
                            </DropdownItem>
                        </DropdownMenu>
                    )}
                </NavbarMenu>
            )}
        </Navbar>
    );
}
