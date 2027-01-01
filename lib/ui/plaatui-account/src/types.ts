/*
 * Copyright (c) 2026-2027 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// The account types of the API, keep these the same as `src/auth/api.rs` of small-web-framework

export type UserTheme = 'system' | 'light' | 'dark';
export type UserRole = 'normal' | 'admin';

export interface User {
    id: string;
    firstName: string;
    lastName: string;
    email: string;
    theme: UserTheme;
    language: string;
    role: UserRole;
    oidcLinked: boolean;
    createdAt: string;
    updatedAt: string;
}

export interface Session {
    id: string;
    userId: string;
    ip: { address?: string; latitude?: number; longitude?: number; country?: string; city?: string };
    client: { name?: string; version?: string; os?: string };
    expiresAt: string;
    createdAt: string;
    updatedAt: string;
}

export interface Pagination {
    page: number;
    limit: number;
    total: number;
}

export interface AuthConfig {
    passwordEnabled: boolean;
    passwordResetEnabled: boolean;
    oidcName?: string;
    oidcRolesSynced: boolean;
}

export interface UserBody {
    firstName: string;
    lastName: string;
    email: string;
    password?: string;
    role: UserRole;
}

export interface UserUpdateBody extends UserBody {
    currentPassword?: string;
    theme: UserTheme;
    language: string;
}
