/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import {
    ArrowLeftIcon,
    Button,
    Card,
    CardDescription,
    CardTitle,
    ConfirmDialog,
    ContentSaveIcon,
    DangerTextButton,
    DeleteOutlineIcon,
    Form,
    FormActions,
    FormField,
    FormFooter,
    FormInput,
    FormMessage,
    FormRow,
    FormSelect,
    ICON_MIME_TYPES,
    IconButton,
    IconText,
    ImageOutlineIcon,
    LoadingText,
    Page,
    PageTitle,
    QrcodeScanIcon,
    readIconFile,
    SecondaryButton,
    SectionLabel,
    showToast,
    TextButton,
} from 'plaatui';
import { useEffect, useRef, useState } from 'preact/hooks';
import { useLocation, useParams } from 'wouter-preact';
import {
    type AccountCreateBody,
    type Group,
    type OtpAlgorithm,
    type OtpType,
    type Report,
} from '../../../src-gen/api.ts';
import { AccountCard } from '../../components/account-card.tsx';
import { AccountIcon } from '../../components/account-icon.tsx';
import { AppLayout } from '../../components/app-layout.tsx';
import { QrScannerDialog } from '../../components/qr-scanner-dialog.tsx';
import {
    createAccount,
    deleteAccount,
    getAccount,
    parseImport,
    updateAccount,
} from '../../services/accounts.service.ts';
import { listGroups } from '../../services/groups.service.ts';
import { errorText, t } from '../../services/i18n.service.ts';
import './show.css';

type FormState = Required<Omit<AccountCreateBody, 'groupId' | 'icon'>> & { groupId: string; icon: string };

const MAX_ICON_SIZE = 128 * 1024;

const EMPTY_FORM: FormState = {
    groupId: '',
    otpType: 'totp',
    service: '',
    account: '',
    secret: '',
    algorithm: 'sha1',
    digits: 6,
    period: 30,
    counter: 0,
    icon: '',
};

export function AccountsShow() {
    const params = useParams<{ account_id?: string }>();
    const accountId = params.account_id;
    const [, navigate] = useLocation();
    const [form, setForm] = useState<FormState | null>(accountId ? null : EMPTY_FORM);
    const [groups, setGroups] = useState<Group[]>([]);
    const [uri, setUri] = useState('');
    const [uriError, setUriError] = useState(false);
    const [scanOpen, setScanOpen] = useState(false);
    const [deleteOpen, setDeleteOpen] = useState(false);
    const [loading, setLoading] = useState(false);
    const [report, setReport] = useState<Report | null>(null);
    const [iconError, setIconError] = useState(false);
    const iconInputRef = useRef<HTMLInputElement>(null);

    useEffect(() => {
        document.title = `Plaat2FA - ${accountId ? t('page.edit_account') : t('page.create_account')}`;
        void listGroups().then(setGroups);
        if (accountId) {
            void getAccount(accountId).then((account) => {
                if (!account) return navigate('/', { replace: true });
                setForm({ ...account, groupId: account.groupId ?? '', icon: account.icon ?? '' });
            });
        }
    }, [accountId]);

    if (!form) {
        return (
            <AppLayout>
                <Page size="narrow">
                    <LoadingText initial>{t('app.loading')}</LoadingText>
                </Page>
            </AppLayout>
        );
    }

    function update<K extends keyof FormState>(key: K, value: FormState[K]) {
        setForm((form) => form && { ...form, [key]: value });
    }

    // Fill in the form from an otpauth link, the server parses it like an import
    async function applyUri(text: string) {
        const { data } = await parseImport(text);
        const imported = data?.accounts.length === 1 ? data.accounts[0] : null;
        setUriError(!imported);
        if (!imported) return;
        setUri('');
        setForm((form) => ({
            ...form!,
            otpType: imported.otpType,
            service: imported.service,
            account: imported.account,
            secret: imported.secret,
            algorithm: imported.algorithm,
            digits: imported.digits,
            period: imported.period,
            counter: imported.counter,
            icon: imported.icon ?? form!.icon,
        }));
    }

    async function handleIconChange(event: Event) {
        const input = event.target as HTMLInputElement;
        const file = input.files?.[0];
        input.value = '';
        if (!file) return;
        try {
            update('icon', await readIconFile(file, MAX_ICON_SIZE));
            setIconError(false);
        } catch {
            setIconError(true);
        }
    }

    async function handleSubmit(event: SubmitEvent) {
        event.preventDefault();
        setLoading(true);
        setReport(null);
        const body: AccountCreateBody = {
            ...form!,
            groupId: form!.groupId || undefined,
            icon: form!.icon || undefined,
        };
        const { data, report } = accountId ? await updateAccount(accountId, body) : await createAccount(body);
        setLoading(false);
        if (data) {
            showToast(accountId ? t('account_form.saved') : t('account_form.created'));
            navigate('/');
        } else {
            setReport(report ?? {});
        }
    }

    async function handleDelete() {
        setDeleteOpen(false);
        if (await deleteAccount(accountId!)) {
            showToast(t('account_form.deleted'));
            navigate('/');
        }
    }

    const isHotp = form.otpType === 'hotp';

    return (
        <AppLayout>
            <Page size="narrow">
                <div class="toolbar">
                    <div class="account-form-title">
                        <IconButton onClick={() => navigate('/')} title={t('account_form.back')} class="has-text-muted">
                            <ArrowLeftIcon class="is-md" />
                        </IconButton>
                        <PageTitle>{accountId ? t('page.edit_account') : t('page.create_account')}</PageTitle>
                    </div>
                    {accountId && (
                        <DangerTextButton onClick={() => setDeleteOpen(true)}>
                            <DeleteOutlineIcon class="is-sm" />
                            {t('account_form.delete')}
                        </DangerTextButton>
                    )}
                </div>

                <div class="list is-large-gap">
                    {!accountId && (
                        <Card>
                            <CardTitle tight>{t('account_form.scan')}</CardTitle>
                            <CardDescription>{t('account_form.scan_hint')}</CardDescription>
                            <Form
                                onSubmit={(event) => {
                                    event.preventDefault();
                                    void applyUri(uri);
                                }}
                            >
                                <FormField
                                    id="uri"
                                    label={t('account_form.uri')}
                                    error={uriError && t('account_form.uri_error')}
                                >
                                    <div class="account-form-uri">
                                        <FormInput
                                            id="uri"
                                            type="text"
                                            placeholder="otpauth://totp/…"
                                            autoComplete="off"
                                            value={uri}
                                            onInput={(e) => setUri((e.target as HTMLInputElement).value)}
                                        />
                                        <SecondaryButton type="submit" disabled={!uri}>
                                            {t('account_form.uri_apply')}
                                        </SecondaryButton>
                                    </div>
                                </FormField>
                                <FormActions flush>
                                    <Button type="button" onClick={() => setScanOpen(true)}>
                                        <QrcodeScanIcon class="is-sm" />
                                        {t('account_form.scan')}
                                    </Button>
                                </FormActions>
                            </Form>
                        </Card>
                    )}

                    <Card>
                        <Form onSubmit={handleSubmit}>
                            <div class="account-form-icon">
                                <AccountIcon service={form.service || '?'} icon={form.icon || undefined} large />
                                <div>
                                    <input
                                        ref={iconInputRef}
                                        type="file"
                                        accept={ICON_MIME_TYPES.join(',')}
                                        hidden
                                        onChange={handleIconChange}
                                    />
                                    <TextButton type="button" onClick={() => iconInputRef.current?.click()}>
                                        <ImageOutlineIcon class="is-sm" />
                                        {t('account_form.icon_upload')}
                                    </TextButton>
                                    {form.icon && (
                                        <DangerTextButton type="button" onClick={() => update('icon', '')}>
                                            {t('account_form.icon_remove')}
                                        </DangerTextButton>
                                    )}
                                    <FormMessage
                                        type="error"
                                        message={
                                            (iconError && t('error.icon_invalid', '128')) || errorText(report, 'icon')
                                        }
                                    />
                                </div>
                            </div>

                            <FormRow>
                                <FormField
                                    id="service"
                                    label={t('account_form.service')}
                                    error={errorText(report, 'service')}
                                >
                                    <FormInput
                                        id="service"
                                        type="text"
                                        required
                                        placeholder={t('account_form.service_placeholder')}
                                        value={form.service}
                                        onInput={(e) => update('service', (e.target as HTMLInputElement).value)}
                                    />
                                </FormField>
                                <FormField
                                    id="account"
                                    label={t('account_form.account')}
                                    error={errorText(report, 'account')}
                                >
                                    <FormInput
                                        id="account"
                                        type="text"
                                        placeholder={t('account_form.account_placeholder')}
                                        value={form.account}
                                        onInput={(e) => update('account', (e.target as HTMLInputElement).value)}
                                    />
                                </FormField>
                            </FormRow>

                            <FormField id="secret" label={t('account_form.secret')} error={errorText(report, 'secret')}>
                                <FormInput
                                    id="secret"
                                    type="text"
                                    required
                                    autoComplete="off"
                                    spellcheck={false}
                                    class="account-form-secret"
                                    placeholder={t('account_form.secret_placeholder')}
                                    value={form.secret}
                                    onInput={(e) => update('secret', (e.target as HTMLInputElement).value)}
                                />
                            </FormField>

                            <FormRow>
                                <FormField id="otpType" label={t('account_form.type')}>
                                    <FormSelect
                                        id="otpType"
                                        value={form.otpType}
                                        onChange={(e) => {
                                            const otpType = (e.target as HTMLSelectElement).value as OtpType;
                                            update('otpType', otpType);
                                            if (otpType === 'steam') update('digits', 5);
                                            else if (form.otpType === 'steam') update('digits', 6);
                                        }}
                                    >
                                        <option value="totp">{t('account_form.type_totp')}</option>
                                        <option value="hotp">{t('account_form.type_hotp')}</option>
                                        <option value="steam">{t('account_form.type_steam')}</option>
                                    </FormSelect>
                                </FormField>
                                <FormField
                                    id="groupId"
                                    label={t('account_form.group')}
                                    error={errorText(report, 'group_id')}
                                >
                                    <FormSelect
                                        id="groupId"
                                        value={form.groupId}
                                        onChange={(e) => update('groupId', (e.target as HTMLSelectElement).value)}
                                    >
                                        <option value="">{t('account_form.group_none')}</option>
                                        {groups.map((group) => (
                                            <option key={group.id} value={group.id}>
                                                {group.name}
                                            </option>
                                        ))}
                                    </FormSelect>
                                </FormField>
                            </FormRow>

                            {form.otpType !== 'steam' && (
                                <details class="account-form-advanced">
                                    <summary>{t('account_form.advanced')}</summary>
                                    <FormRow>
                                        <FormField id="algorithm" label={t('account_form.algorithm')}>
                                            <FormSelect
                                                id="algorithm"
                                                value={form.algorithm}
                                                onChange={(e) =>
                                                    update(
                                                        'algorithm',
                                                        (e.target as HTMLSelectElement).value as OtpAlgorithm,
                                                    )
                                                }
                                            >
                                                <option value="sha1">SHA-1</option>
                                                <option value="sha256">SHA-256</option>
                                                <option value="sha512">SHA-512</option>
                                            </FormSelect>
                                        </FormField>
                                        <FormField
                                            id="digits"
                                            label={t('account_form.digits')}
                                            error={errorText(report, 'digits')}
                                        >
                                            <FormInput
                                                id="digits"
                                                type="number"
                                                min={5}
                                                max={10}
                                                value={form.digits}
                                                onInput={(e) =>
                                                    update('digits', Number((e.target as HTMLInputElement).value))
                                                }
                                            />
                                        </FormField>
                                        {isHotp ? (
                                            <FormField
                                                id="counter"
                                                label={t('account_form.counter')}
                                                error={errorText(report, 'counter')}
                                            >
                                                <FormInput
                                                    id="counter"
                                                    type="number"
                                                    min={0}
                                                    value={form.counter}
                                                    onInput={(e) =>
                                                        update('counter', Number((e.target as HTMLInputElement).value))
                                                    }
                                                />
                                            </FormField>
                                        ) : (
                                            <FormField
                                                id="period"
                                                label={t('account_form.period')}
                                                error={errorText(report, 'period')}
                                            >
                                                <FormInput
                                                    id="period"
                                                    type="number"
                                                    min={1}
                                                    max={3600}
                                                    value={form.period}
                                                    onInput={(e) =>
                                                        update('period', Number((e.target as HTMLInputElement).value))
                                                    }
                                                />
                                            </FormField>
                                        )}
                                    </FormRow>
                                </details>
                            )}

                            {form.secret && (
                                <div class="account-form-preview">
                                    <SectionLabel>{t('account_form.preview')}</SectionLabel>
                                    <AccountCard
                                        account={{
                                            ...form,
                                            service: form.service || '?',
                                            groupId: undefined,
                                            icon: form.icon || undefined,
                                        }}
                                    />
                                </div>
                            )}

                            <FormFooter>
                                <FormMessage type="error" message={report && t('form.errors_occurred')} />
                                <FormActions flush>
                                    <Button type="submit" disabled={loading}>
                                        <IconText>
                                            <ContentSaveIcon class="is-sm" />
                                            {accountId
                                                ? loading
                                                    ? t('account_form.saving')
                                                    : t('account_form.save')
                                                : loading
                                                  ? t('account_form.creating')
                                                  : t('account_form.create')}
                                        </IconText>
                                    </Button>
                                </FormActions>
                            </FormFooter>
                        </Form>
                    </Card>
                </div>
            </Page>

            {scanOpen && (
                <QrScannerDialog
                    onResult={(text) => {
                        setScanOpen(false);
                        void applyUri(text);
                    }}
                    onClose={() => setScanOpen(false)}
                />
            )}
            {deleteOpen && (
                <ConfirmDialog
                    title={t('account_form.delete')}
                    message={t('account_form.confirm_delete', form.service)}
                    confirmLabel={t('account_form.delete')}
                    cancelLabel={t('dialog.cancel')}
                    closeLabel={t('dialog.close')}
                    onConfirm={handleDelete}
                    onClose={() => setDeleteOpen(false)}
                />
            )}
        </AppLayout>
    );
}
