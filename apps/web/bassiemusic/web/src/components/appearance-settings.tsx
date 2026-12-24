/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { type User, type UserTheme } from '../../src-gen/api.ts';
import { saveDesktopAppearance } from '../services/desktop.service.ts';
import { t } from '../services/i18n.service.ts';
import { $authUser, isDesktop } from '../services/session.service.ts';
import { showToast } from '../services/toast.service.ts';
import { updateUser } from '../services/users.service.ts';
import { SelectField } from './form.tsx';

// The theme and language, which change directly
export function AppearanceSettings() {
    const user = $authUser.value!;

    async function change(changes: Partial<Pick<User, 'theme' | 'language'>>) {
        $authUser.value = { ...user, ...changes };
        if (isDesktop()) {
            saveDesktopAppearance($authUser.value);
            return;
        }
        const { data } = await updateUser(user, changes);
        if (data) return;
        $authUser.value = user;
        showToast(t('app.save_error'), { error: true });
    }

    return (
        <section class="box">
            <h2 class="title is-5">{t('settings.appearance')}</h2>
            <div class="field-row">
                <SelectField<UserTheme>
                    id="theme"
                    label={t('settings.theme')}
                    value={user.theme}
                    options={{
                        system: t('settings.system'),
                        light: t('settings.theme_light'),
                        dark: t('settings.theme_dark'),
                    }}
                    onValue={(theme) => void change({ theme })}
                />
                <SelectField
                    id="language"
                    label={t('settings.language')}
                    value={user.language}
                    options={{ system: t('settings.system'), en: 'English', nl: 'Nederlands' }}
                    onValue={(language) => void change({ language })}
                />
            </div>
        </section>
    );
}
