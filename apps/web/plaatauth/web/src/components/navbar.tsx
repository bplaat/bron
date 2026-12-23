/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import {
    CogIcon,
    DropdownDivider,
    DropdownItem,
    LogoutIcon,
    Navbar,
    NavbarBrand,
    NavbarSpacer,
    NavbarUserMenu,
    SecurityIcon,
} from 'plaatui';
import { useLocation } from 'wouter-preact';
import { $authUser, logout } from '../services/auth.service.ts';
import { t } from '../services/i18n.service.ts';
import { initials } from '../utils.ts';

export function PlaatAuthNavbar() {
    const user = $authUser.value;
    const [, navigate] = useLocation();

    async function handleLogout() {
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
                <NavbarUserMenu name={user.name} initials={initials(user.name)}>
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
