/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import {
    Badge,
    Button,
    Card,
    CardDescription,
    CardTitle,
    CheckIcon,
    ContentCopyIcon,
    copyText,
    DangerButton,
    Dialog,
    Form,
    FormActions,
    FormField,
    FormInput,
    FormMessage,
    IconText,
    LockIcon,
    Page,
    PageTitle,
    RefreshIcon,
    SecondaryButton,
    ShieldKeyIcon,
    showToast,
} from 'plaatui';
import { useEffect, useState } from 'preact/hooks';
import { type MfaSetupResponse, type Report } from '../../../src-gen/api.ts';
import { QrCode } from '../../components/qr-code.tsx';
import { SettingsLayout } from '../../components/settings-layout.tsx';
import { changePassword, disableMfa, enableMfa, newRecoveryCodes, setupMfa } from '../../services/account.service.ts';
import { $authUser } from '../../services/auth.service.ts';
import { errorText, t } from '../../services/i18n.service.ts';

function PasswordCard() {
    const [currentPassword, setCurrentPassword] = useState('');
    const [newPassword, setNewPassword] = useState('');
    const [confirmPassword, setConfirmPassword] = useState('');
    const [loading, setLoading] = useState(false);
    const [changed, setChanged] = useState(false);
    const [report, setReport] = useState<Report | null>(null);

    async function handleSubmit(e: SubmitEvent) {
        e.preventDefault();
        setChanged(false);
        if (newPassword !== confirmPassword) {
            setReport({ confirm_password: ['password_mismatch'] });
            return;
        }
        setReport(null);
        setLoading(true);
        const { report } = await changePassword(currentPassword, newPassword);
        setLoading(false);
        if (report === null) {
            setChanged(true);
            setCurrentPassword('');
            setNewPassword('');
            setConfirmPassword('');
        } else {
            setReport(report);
        }
    }

    const field = (id: string, label: string, value: string, set: (v: string) => void, autocomplete: string) => (
        <FormField
            id={id}
            label={label}
            error={errorText(
                report,
                id.replace(/[A-Z]/g, (c) => `_${c.toLowerCase()}`),
            )}
        >
            <FormInput
                id={id}
                type="password"
                required
                maxLength={128}
                autocomplete={autocomplete}
                value={value}
                onInput={(e) => set((e.target as HTMLInputElement).value)}
            />
        </FormField>
    );

    return (
        <Card>
            <CardTitle>{t('settings.password_heading')}</CardTitle>
            <CardDescription>{t('settings.password_description')}</CardDescription>
            <Form onSubmit={handleSubmit}>
                {field(
                    'currentPassword',
                    t('settings.current_password'),
                    currentPassword,
                    setCurrentPassword,
                    'current-password',
                )}
                {field('newPassword', t('settings.new_password'), newPassword, setNewPassword, 'new-password')}
                {field(
                    'confirmPassword',
                    t('settings.confirm_password'),
                    confirmPassword,
                    setConfirmPassword,
                    'new-password',
                )}
                <FormMessage type="success" message={changed && t('settings.password_changed')} />
                <FormMessage
                    type="error"
                    message={
                        report && t(Object.keys(report).length > 0 ? 'form.errors_occurred' : 'forgot_password.error')
                    }
                />
                <FormActions>
                    <Button type="submit" disabled={loading}>
                        <IconText>
                            <LockIcon class="is-sm" />
                            {loading ? t('settings.changing_password') : t('settings.change_password')}
                        </IconText>
                    </Button>
                </FormActions>
            </Form>
        </Card>
    );
}

function RecoveryCodesDialog({ codes, onClose }: { codes: string[]; onClose: () => void }) {
    return (
        <Dialog closeLabel={t('dialog.close')} title={t('mfa.recovery_codes')} onClose={onClose}>
            <p class="help">{t('mfa.recovery_codes_help')}</p>
            <div class="code-block recovery-codes">
                {codes.map((code) => (
                    <span key={code}>{code}</span>
                ))}
            </div>
            <FormActions flush>
                <SecondaryButton
                    type="button"
                    onClick={async () => {
                        if (await copyText(codes.join('\n'))) showToast(t('mfa.copied'));
                        else showToast(t('app.copy_failed'), { error: true });
                    }}
                >
                    <IconText>
                        <ContentCopyIcon class="is-sm" />
                        {t('mfa.copy')}
                    </IconText>
                </SecondaryButton>
                <Button type="button" onClick={onClose}>
                    <IconText>
                        <CheckIcon class="is-sm" />
                        {t('mfa.saved_codes')}
                    </IconText>
                </Button>
            </FormActions>
        </Dialog>
    );
}

// Asks the password before a sensitive MFA change
function PasswordDialog({
    title,
    action,
    danger,
    onSubmit,
    onClose,
}: {
    title: string;
    action: string;
    danger?: boolean;
    onSubmit: (password: string) => Promise<Report | null>;
    onClose: () => void;
}) {
    const [password, setPassword] = useState('');
    const [error, setError] = useState<string | null>(null);
    const [loading, setLoading] = useState(false);
    const SubmitButton = danger ? DangerButton : Button;

    async function handleSubmit(e: SubmitEvent) {
        e.preventDefault();
        setLoading(true);
        const report = await onSubmit(password);
        setLoading(false);
        if (report) setError(errorText(report, 'password') ?? t('forgot_password.error'));
    }

    return (
        <Dialog closeLabel={t('dialog.close')} title={title} onClose={onClose}>
            <Form onSubmit={handleSubmit}>
                <FormField id="mfaPassword" label={t('settings.current_password')} error={error}>
                    <FormInput
                        id="mfaPassword"
                        type="password"
                        required
                        maxLength={128}
                        autocomplete="current-password"
                        value={password}
                        onInput={(e) => setPassword((e.target as HTMLInputElement).value)}
                    />
                </FormField>
                <FormActions flush>
                    <SecondaryButton type="button" onClick={onClose}>
                        {t('dialog.cancel')}
                    </SecondaryButton>
                    <SubmitButton type="submit" disabled={loading}>
                        <IconText>
                            {danger ? <ShieldKeyIcon class="is-sm" /> : <RefreshIcon class="is-sm" />}
                            {action}
                        </IconText>
                    </SubmitButton>
                </FormActions>
            </Form>
        </Dialog>
    );
}

function MfaCard() {
    const user = $authUser.value!;
    const [setup, setSetup] = useState<MfaSetupResponse | null>(null);
    const [code, setCode] = useState('');
    const [codeError, setCodeError] = useState<string | null>(null);
    const [recoveryCodes, setRecoveryCodes] = useState<string[] | null>(null);
    const [dialog, setDialog] = useState<'setup' | 'disable' | 'recovery' | null>(null);

    async function handleSetup(password: string) {
        const { data, report } = await setupMfa(password);
        if (!data) return report;
        setDialog(null);
        setSetup(data);
        return null;
    }

    async function handleEnable(e: SubmitEvent) {
        e.preventDefault();
        const { data, report } = await enableMfa(code);
        if (data) {
            $authUser.value = { ...user, mfaEnabled: true };
            setSetup(null);
            setCode('');
            setCodeError(null);
            setRecoveryCodes(data.codes);
        } else {
            setCodeError(errorText(report, 'code') ?? t('error.code_invalid'));
        }
    }

    async function handleDisable(password: string) {
        const { report } = await disableMfa(password);
        if (report !== null) return report;
        $authUser.value = { ...user, mfaEnabled: false };
        setDialog(null);
        return null;
    }

    async function handleRecoveryCodes(password: string) {
        const { data, report } = await newRecoveryCodes(password);
        if (!data) return report;
        setDialog(null);
        setRecoveryCodes(data.codes);
        return null;
    }

    return (
        <Card>
            <CardTitle>
                <IconText>
                    {t('mfa.heading')}
                    {user.mfaEnabled && <Badge accent>{t('mfa.enabled')}</Badge>}
                </IconText>
            </CardTitle>
            <CardDescription>{t('mfa.description')}</CardDescription>

            {!user.mfaEnabled && !setup && (
                <FormActions>
                    <Button onClick={() => setDialog('setup')}>
                        <IconText>
                            <ShieldKeyIcon class="is-sm" />
                            {t('mfa.setup')}
                        </IconText>
                    </Button>
                </FormActions>
            )}

            {setup && (
                <Form onSubmit={handleEnable}>
                    <p class="help">{t('mfa.scan')}</p>
                    <QrCode value={setup.uri} label={t('mfa.qr_label')} />
                    <p class="code-block">{setup.secret}</p>
                    <FormField id="mfaCode" label={t('mfa.code')} error={codeError}>
                        <FormInput
                            id="mfaCode"
                            type="text"
                            inputMode="numeric"
                            autocomplete="one-time-code"
                            required
                            maxLength={6}
                            value={code}
                            onInput={(e) => setCode((e.target as HTMLInputElement).value)}
                        />
                    </FormField>
                    <FormActions>
                        <SecondaryButton type="button" onClick={() => setSetup(null)}>
                            {t('dialog.cancel')}
                        </SecondaryButton>
                        <Button type="submit">
                            <IconText>
                                <ShieldKeyIcon class="is-sm" />
                                {t('mfa.enable')}
                            </IconText>
                        </Button>
                    </FormActions>
                </Form>
            )}

            {user.mfaEnabled && (
                <FormActions>
                    <SecondaryButton onClick={() => setDialog('recovery')}>
                        <IconText>
                            <RefreshIcon class="is-sm" />
                            {t('mfa.new_recovery_codes')}
                        </IconText>
                    </SecondaryButton>
                    <DangerButton onClick={() => setDialog('disable')}>
                        <IconText>
                            <ShieldKeyIcon class="is-sm" />
                            {t('mfa.disable')}
                        </IconText>
                    </DangerButton>
                </FormActions>
            )}

            {dialog === 'setup' && (
                <PasswordDialog
                    title={t('mfa.setup')}
                    action={t('mfa.setup')}
                    onSubmit={handleSetup}
                    onClose={() => setDialog(null)}
                />
            )}
            {dialog === 'disable' && (
                <PasswordDialog
                    title={t('mfa.disable')}
                    action={t('mfa.disable')}
                    danger
                    onSubmit={handleDisable}
                    onClose={() => setDialog(null)}
                />
            )}
            {dialog === 'recovery' && (
                <PasswordDialog
                    title={t('mfa.new_recovery_codes')}
                    action={t('mfa.generate')}
                    onSubmit={handleRecoveryCodes}
                    onClose={() => setDialog(null)}
                />
            )}
            {recoveryCodes && <RecoveryCodesDialog codes={recoveryCodes} onClose={() => setRecoveryCodes(null)} />}
        </Card>
    );
}

export function SettingsSecurity() {
    useEffect(() => {
        document.title = `PlaatAuth - ${t('page.security')}`;
    }, []);

    return (
        <SettingsLayout>
            <Page size="narrow">
                <PageTitle>{t('settings.security')}</PageTitle>
                <div class="list is-large-gap">
                    {$authUser.value!.hasPassword && <PasswordCard />}
                    <MfaCard />
                </div>
            </Page>
        </SettingsLayout>
    );
}
