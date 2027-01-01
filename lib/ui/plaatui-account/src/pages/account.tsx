/*
 * Copyright (c) 2026-2027 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { useSignal } from '@preact/signals';
import {
    bindValue,
    Button,
    Card,
    CardTitle,
    ContentSaveIcon,
    Form,
    FormActions,
    FormField,
    FormFooter,
    FormInput,
    FormMessage,
    FormRow,
    FormSelect,
    IconText,
    LockIcon,
    Page,
    PageTitle,
    type Report,
    useTitle,
} from 'plaatui';
import { $authConfig, $authUser } from '../auth.ts';
import { accountConfig } from '../config.ts';
import { type UserTheme } from '../types.ts';
import { changePassword, updateUser } from '../users.ts';

export function AccountPage() {
    const { t, errorText } = accountConfig().i18n;
    const user = $authUser.value!;
    useTitle(t('page.settings'));

    const firstName = useSignal(user.firstName);
    const lastName = useSignal(user.lastName);
    const email = useSignal(user.email);
    const emailPassword = useSignal('');
    const theme = useSignal<UserTheme>(user.theme);
    const language = useSignal(user.language);
    const profileLoading = useSignal(false);
    const profileSaved = useSignal(false);
    const profileReport = useSignal<Report | null>(null);

    const oldPassword = useSignal('');
    const newPassword = useSignal('');
    const confirmPassword = useSignal('');
    const passwordLoading = useSignal(false);
    const passwordChanged = useSignal(false);
    const passwordReport = useSignal<Report | null>(null);

    // Whoever has the email can reset the password, so changing it needs the password
    const needsPassword = user.role !== 'admin' && email.value !== user.email;
    // The first OIDC login links by email, so then only admins change emails
    const canChangeEmail = !$authConfig.value.oidcName || user.role === 'admin';

    async function handleProfileSubmit(event: SubmitEvent) {
        event.preventDefault();
        profileSaved.value = false;
        profileReport.value = null;
        profileLoading.value = true;
        const { data: updated, report } = await updateUser(user.id, {
            firstName: firstName.value,
            lastName: lastName.value,
            email: email.value,
            theme: theme.value,
            language: language.value,
            role: user.role,
            currentPassword: needsPassword ? emailPassword.value : undefined,
        });
        profileLoading.value = false;
        if (updated) {
            $authUser.value = updated;
            profileSaved.value = true;
            emailPassword.value = '';
        } else {
            profileReport.value = report;
        }
    }

    async function handlePasswordSubmit(event: SubmitEvent) {
        event.preventDefault();
        passwordChanged.value = false;
        if (newPassword.value !== confirmPassword.value) {
            passwordReport.value = { confirm_password: ['password_mismatch'] };
            return;
        }
        passwordReport.value = null;
        passwordLoading.value = true;
        const { report } = await changePassword(user.id, oldPassword.value, newPassword.value);
        passwordLoading.value = false;
        passwordReport.value = report;
        if (!report) {
            passwordChanged.value = true;
            oldPassword.value = '';
            newPassword.value = '';
            confirmPassword.value = '';
        }
    }

    return (
        <Page size="narrow">
            <PageTitle>{t('settings.account')}</PageTitle>

            <div class="list is-large-gap">
                <Card>
                    <CardTitle>{t('settings.profile_heading')}</CardTitle>
                    <Form onSubmit={handleProfileSubmit}>
                        <FormRow>
                            <FormField
                                id="firstName"
                                label={t('settings.first_name')}
                                error={errorText(profileReport.value, 'first_name')}
                            >
                                <FormInput id="firstName" type="text" required {...bindValue(firstName)} />
                            </FormField>
                            <FormField
                                id="lastName"
                                label={t('settings.last_name')}
                                error={errorText(profileReport.value, 'last_name')}
                            >
                                <FormInput id="lastName" type="text" required {...bindValue(lastName)} />
                            </FormField>
                        </FormRow>

                        <FormField
                            id="email"
                            label={t('settings.email')}
                            error={errorText(profileReport.value, 'email')}
                        >
                            <FormInput
                                id="email"
                                type="email"
                                required
                                disabled={!canChangeEmail}
                                {...bindValue(email)}
                            />
                            {!canChangeEmail && <p class="help">{t('settings.email_admin_only')}</p>}
                        </FormField>

                        {needsPassword && (
                            <FormField
                                id="emailPassword"
                                label={t('settings.email_password')}
                                error={errorText(profileReport.value, 'current_password')}
                            >
                                <FormInput
                                    id="emailPassword"
                                    type="password"
                                    autocomplete="current-password"
                                    {...bindValue(emailPassword)}
                                />
                            </FormField>
                        )}

                        <FormRow>
                            <FormField id="theme" label={t('settings.theme')}>
                                <FormSelect id="theme" {...bindValue(theme)}>
                                    <option value="system">{t('settings.theme_system')}</option>
                                    <option value="light">{t('settings.theme_light')}</option>
                                    <option value="dark">{t('settings.theme_dark')}</option>
                                </FormSelect>
                            </FormField>
                            <FormField id="language" label={t('settings.language')}>
                                <FormSelect id="language" {...bindValue(language)}>
                                    <option value="system">{t('settings.language_system')}</option>
                                    <option value="en">{t('settings.language_en')}</option>
                                    <option value="nl">{t('settings.language_nl')}</option>
                                </FormSelect>
                            </FormField>
                        </FormRow>

                        <FormFooter>
                            <div>
                                <FormMessage type="success" message={profileSaved.value && t('settings.saved')} />
                                <FormMessage type="error" message={profileReport.value && t('form.errors_occurred')} />
                            </div>
                            <FormActions flush>
                                <Button type="submit" disabled={profileLoading.value}>
                                    <IconText>
                                        <ContentSaveIcon class="is-sm" />
                                        {profileLoading.value ? t('settings.saving') : t('settings.save')}
                                    </IconText>
                                </Button>
                            </FormActions>
                        </FormFooter>
                    </Form>
                </Card>

                {$authConfig.value.passwordEnabled && (
                    <Card>
                        <CardTitle>{t('settings.password_heading')}</CardTitle>
                        <Form onSubmit={handlePasswordSubmit}>
                            <FormField
                                id="oldPassword"
                                label={t('settings.current_password')}
                                error={errorText(passwordReport.value, 'old_password')}
                            >
                                <FormInput
                                    id="oldPassword"
                                    type="password"
                                    autocomplete="current-password"
                                    required
                                    placeholder="••••••••"
                                    {...bindValue(oldPassword)}
                                />
                            </FormField>
                            <FormField
                                id="newPassword"
                                label={t('settings.new_password')}
                                error={errorText(passwordReport.value, 'new_password')}
                            >
                                <FormInput
                                    id="newPassword"
                                    type="password"
                                    autocomplete="new-password"
                                    required
                                    placeholder="••••••••"
                                    {...bindValue(newPassword)}
                                />
                            </FormField>
                            <FormField
                                id="confirmPassword"
                                label={t('settings.confirm_password')}
                                error={errorText(passwordReport.value, 'confirm_password')}
                            >
                                <FormInput
                                    id="confirmPassword"
                                    type="password"
                                    autocomplete="new-password"
                                    required
                                    placeholder="••••••••"
                                    {...bindValue(confirmPassword)}
                                />
                            </FormField>

                            <FormFooter>
                                <div>
                                    <FormMessage
                                        type="success"
                                        message={passwordChanged.value && t('settings.password_changed')}
                                    />
                                    <FormMessage
                                        type="error"
                                        message={passwordReport.value && t('form.errors_occurred')}
                                    />
                                </div>
                                <FormActions flush>
                                    <Button type="submit" disabled={passwordLoading.value}>
                                        <IconText>
                                            <LockIcon class="is-sm" />
                                            {passwordLoading.value
                                                ? t('settings.changing_password')
                                                : t('settings.change_password')}
                                        </IconText>
                                    </Button>
                                </FormActions>
                            </FormFooter>
                        </Form>
                    </Card>
                )}
            </div>
        </Page>
    );
}
