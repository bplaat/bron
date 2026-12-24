/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { type User, type UserUpdateBody } from '../../src-gen/api.ts';
import { type Result, sendJson } from './api.service.ts';
import { $authUser } from './session.service.ts';

// Changes some fields of a user, the api needs all of them
export async function updateUser(user: User, changes: Partial<UserUpdateBody>): Promise<Result<User>> {
    const { firstName, lastName, email, theme, language, role } = user;
    const result = await sendJson<User>(`/api/users/${user.id}`, 'PUT', {
        firstName,
        lastName,
        email,
        theme,
        language,
        role,
        ...changes,
    } satisfies UserUpdateBody);
    if (result.data?.id === $authUser.value?.id) $authUser.value = result.data;
    return result;
}
