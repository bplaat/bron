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
    NavbarSpacer,
    NavbarUserButton,
    NavbarUserName,
    SecurityIcon,
    useClickOutside,
} from 'plaatui';
import { useState } from 'preact/hooks';
import { useLocation } from 'wouter-preact';
import { $authUser, logout } from '../services/auth.service.ts';
import { t } from '../services/i18n.service.ts';
import { initials } from '../utils.ts';

export function PlaatAuthNavbar() {
    const user = $authUser.value;
    const [dropdownOpen, setDropdownOpen] = useState(false);
    const dropdownRef = useClickOutside<HTMLDivElement>(dropdownOpen, () => setDropdownOpen(false));
    const [, navigate] = useLocation();

    async function handleLogout() {
        setDropdownOpen(false);
        await logout();
        navigate('/login');
    }

    return (
        <Navbar>
            <NavbarBrand
                href="/"
                image="/assets/icon.svg"
                name="PlaatAuth"
                onClick={(event) => {
                    event.preventDefault();
                    navigate('/');
                }}
            />

            <NavbarSpacer />

            {user && (
                <NavbarMenu ref={dropdownRef}>
                    <NavbarUserButton onClick={() => setDropdownOpen(!dropdownOpen)}>
                        <Avatar>{initials(user.name)}</Avatar>
                        <NavbarUserName>{user.name}</NavbarUserName>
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
