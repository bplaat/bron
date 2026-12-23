/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import {
    Badge,
    Button,
    Card,
    CardTitle,
    ContentSaveIcon,
    EmailOutlineIcon,
    Form,
    FormActions,
    FormField,
    FormInput,
    FormMessage,
    FormRow,
    FormSelect,
    IconText,
    Page,
    PageTitle,
    SecondaryButton,
} from 'plaatui';
import { useEffect, useState } from 'preact/hooks';
import { type Report, type UserTheme } from '../../../src-gen/api.ts';
import { SettingsLayout } from '../../components/settings-layout.tsx';
import { sendVerificationEmail, updateAccount, type VerificationResult } from '../../services/account.service.ts';
import { $authUser, $mailEnabled } from '../../services/auth.service.ts';
import { errorText, t } from '../../services/i18n.service.ts';
import './account.css';

export function SettingsAccount() {
    const user = $authUser.value!;
    const [name, setName] = useState(user.name);
    const [email, setEmail] = useState(user.email);
    const [emailPassword, setEmailPassword] = useState('');
    const [theme, setTheme] = useState<UserTheme>(user.theme);
    const [language, setLanguage] = useState(user.language);
    const [loading, setLoading] = useState(false);
    const [saved, setSaved] = useState(false);
    const [pendingEmail, setPendingEmail] = useState<string | null>(null);
    const [report, setReport] = useState<Report | null>(null);
    const [verification, setVerification] = useState<VerificationResult | 'sending' | null>(null);

    useEffect(() => {
        document.title = `PlaatAuth - ${t('page.settings')}`;
    }, []);

    // Whoever has the email can reset the password, so changing it needs the password
    const emailChanged = email.toLowerCase() !== user.email.toLowerCase();

    async function handleSubmit(e: SubmitEvent) {
        e.preventDefault();
        setSaved(false);
        setPendingEmail(null);
        setReport(null);
        setLoading(true);
        const { data, report } = await updateAccount({
            name,
            email,
            theme,
            language,
            currentPassword: emailChanged ? emailPassword : undefined,
        });
        setLoading(false);
        if (data) {
            // A new email is used once its link is opened, until then the current one stays
            if (email.toLowerCase() !== data.email.toLowerCase()) setPendingEmail(email);
            $authUser.value = data;
            setEmail(data.email);
            setEmailPassword('');
            setVerification(null);
            setSaved(true);
        } else {
            setReport(report ?? {});
        }
    }

    async function handleSendVerification() {
        setVerification('sending');
        setVerification(await sendVerificationEmail());
    }

    return (
        <SettingsLayout>
            <Page size="narrow">
                <PageTitle>{t('settings.account')}</PageTitle>
                <Card>
                    <CardTitle>{t('settings.profile_heading')}</CardTitle>
                    <Form onSubmit={handleSubmit}>
                        <FormField id="username" label={t('settings.username')}>
                            <FormInput id="username" type="text" value={user.username} disabled />
                        </FormField>
                        <FormField id="name" label={t('settings.name')} error={errorText(report, 'name')}>
                            <FormInput
                                id="name"
                                type="text"
                                required
                                maxLength={128}
                                value={name}
                                onInput={(e) => setName((e.target as HTMLInputElement).value)}
                            />
                        </FormField>
                        <FormField id="email" label={t('settings.email')} error={errorText(report, 'email')}>
                            <FormInput
                                id="email"
                                type="email"
                                required
                                maxLength={255}
                                disabled={!$mailEnabled.value}
                                value={email}
                                onInput={(e) => setEmail((e.target as HTMLInputElement).value)}
                            />
                            <div class="email-status">
                                {user.emailVerified ? (
                                    <Badge accent>{t('settings.email_verified')}</Badge>
                                ) : (
                                    <Badge>{t('settings.email_not_verified')}</Badge>
                                )}
                                {!user.emailVerified && $mailEnabled.value && verification !== 'sent' && (
                                    <SecondaryButton
                                        type="button"
                                        disabled={verification === 'sending'}
                                        onClick={handleSendVerification}
                                    >
                                        <IconText>
                                            <EmailOutlineIcon class="is-sm" />
                                            {t('settings.email_send_verification')}
                                        </IconText>
                                    </SecondaryButton>
                                )}
                                {verification && verification !== 'sending' && (
                                    <span class="help">{t(`settings.email_verification_${verification}`)}</span>
                                )}
                            </div>
                            {!$mailEnabled.value && <p class="help">{t('settings.email_admin_only')}</p>}
                            {emailChanged && <p class="help">{t('settings.email_change_help')}</p>}
                            {pendingEmail && <p class="help">{t('settings.email_change_sent', pendingEmail)}</p>}
                        </FormField>
                        {emailChanged && (
                            <FormField
                                id="emailPassword"
                                label={t('settings.email_password')}
                                error={errorText(report, 'current_password')}
                            >
                                <FormInput
                                    id="emailPassword"
                                    type="password"
                                    autocomplete="current-password"
                                    required
                                    maxLength={128}
                                    value={emailPassword}
                                    onInput={(e) => setEmailPassword((e.target as HTMLInputElement).value)}
                                />
                            </FormField>
                        )}
                        <FormRow>
                            <FormField id="theme" label={t('settings.theme')}>
                                <FormSelect
                                    id="theme"
                                    value={theme}
                                    onChange={(e) => setTheme((e.target as HTMLSelectElement).value as UserTheme)}
                                >
                                    <option value="system">{t('settings.theme_system')}</option>
                                    <option value="light">{t('settings.theme_light')}</option>
                                    <option value="dark">{t('settings.theme_dark')}</option>
                                </FormSelect>
                            </FormField>
                            <FormField id="language" label={t('settings.language')}>
                                <FormSelect
                                    id="language"
                                    value={language}
                                    onChange={(e) => setLanguage((e.target as HTMLSelectElement).value)}
                                >
                                    <option value="system">{t('settings.language_system')}</option>
                                    <option value="en">{t('settings.language_en')}</option>
                                    <option value="nl">{t('settings.language_nl')}</option>
                                </FormSelect>
                            </FormField>
                        </FormRow>
                        <FormMessage type="success" message={saved && t('settings.saved')} />
                        <FormMessage type="error" message={report && t('form.errors_occurred')} />
                        <FormActions>
                            <Button type="submit" disabled={loading}>
                                <IconText>
                                    <ContentSaveIcon class="is-sm" />
                                    {loading ? t('settings.saving') : t('settings.save')}
                                </IconText>
                            </Button>
                        </FormActions>
                    </Form>
                </Card>
            </Page>
        </SettingsLayout>
    );
}
