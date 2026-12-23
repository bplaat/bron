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
    Form,
    FormActions,
    FormCheckbox,
    FormField,
    FormFooter,
    FormMessage,
    FormSelect,
    FormTextarea,
    IconText,
    ImportIcon,
    MagnifyIcon,
    Page,
    PageTitle,
    QrcodeScanIcon,
    SecondaryButton,
    showToast,
    UploadIcon,
} from 'plaatui';
import { useEffect, useRef, useState } from 'preact/hooks';
import { useLocation } from 'wouter-preact';
import { type Group, type ImportedAccount, type ImportFormat } from '../../../src-gen/api.ts';
import { AccountIcon } from '../../components/account-icon.tsx';
import { QrScannerDialog } from '../../components/qr-scanner-dialog.tsx';
import { SettingsLayout } from '../../components/settings-layout.tsx';
import { batchCreateAccounts, parseImport } from '../../services/accounts.service.ts';
import { listGroups } from '../../services/groups.service.ts';
import { errorText, t } from '../../services/i18n.service.ts';
import './imports.css';

interface Preview {
    format: ImportFormat;
    accounts: ImportedAccount[];
    selected: boolean[];
}

export function SettingsImports() {
    const [, navigate] = useLocation();
    const [content, setContent] = useState('');
    const [preview, setPreview] = useState<Preview | null>(null);
    const [groups, setGroups] = useState<Group[]>([]);
    const [groupId, setGroupId] = useState('');
    const [scanOpen, setScanOpen] = useState(false);
    const [loading, setLoading] = useState(false);
    const [error, setError] = useState<string | null>(null);
    const fileInputRef = useRef<HTMLInputElement>(null);

    useEffect(() => {
        document.title = `Plaat2FA - ${t('page.imports')}`;
        void listGroups().then(setGroups);
    }, []);

    async function handleFile(event: Event) {
        const input = event.target as HTMLInputElement;
        const file = input.files?.[0];
        input.value = '';
        if (file) setContent(await file.text());
    }

    // Every scanned Google Authenticator export QR code becomes a line
    function handleScan(text: string) {
        setScanOpen(false);
        setContent((content) => (content.trim() ? `${content.trim()}\n${text}` : text));
        showToast(t('settings.imports.qr_added'));
    }

    async function handleParse(event: SubmitEvent) {
        event.preventDefault();
        setError(null);
        setLoading(true);
        const { data, report } = await parseImport(content);
        setLoading(false);
        if (data) {
            setPreview({ ...data, selected: data.accounts.map((account) => !account.isDuplicate) });
        } else {
            setError(errorText(report, 'content') ?? t('error.backup_invalid'));
        }
    }

    async function handleImport(event: SubmitEvent) {
        event.preventDefault();
        const accounts = preview!.accounts
            .filter((_, index) => preview!.selected[index])
            .map(({ isDuplicate: _, ...account }) => ({ ...account, groupId: groupId || undefined }));
        setLoading(true);
        const { data, report } = await batchCreateAccounts(accounts);
        setLoading(false);
        if (data) {
            showToast(t('settings.imports.success', String(data.count)));
            navigate('/');
            return;
        }
        // The report keys are like accounts.{index}.{field}, show the first invalid account
        const [key] = Object.keys(report ?? {});
        const account = key ? accounts[Number(key.split('.')[1])] : undefined;
        setError(
            account
                ? t('settings.imports.failed_account', account.service || '?', errorText(report, key)!)
                : t('settings.imports.failed'),
        );
    }

    function toggle(index: number) {
        setPreview((preview) => ({
            ...preview!,
            selected: preview!.selected.map((selected, i) => (i === index ? !selected : selected)),
        }));
    }

    const selectedCount = preview?.selected.filter(Boolean).length ?? 0;

    return (
        <SettingsLayout>
            <Page size="narrow">
                <PageTitle>{t('settings.imports.heading')}</PageTitle>

                {!preview ? (
                    <Card>
                        <CardDescription>{t('settings.imports.desc')}</CardDescription>
                        <Form onSubmit={handleParse}>
                            <div class="import-sources">
                                <input
                                    ref={fileInputRef}
                                    type="file"
                                    accept=".json,.txt,application/json,text/plain"
                                    aria-label={t('settings.imports.file')}
                                    hidden
                                    onChange={handleFile}
                                />
                                <SecondaryButton type="button" onClick={() => fileInputRef.current?.click()}>
                                    <UploadIcon class="is-sm" />
                                    {t('settings.imports.file')}
                                </SecondaryButton>
                                <SecondaryButton type="button" onClick={() => setScanOpen(true)}>
                                    <QrcodeScanIcon class="is-sm" />
                                    {t('settings.imports.qr')}
                                </SecondaryButton>
                            </div>
                            <FormField id="importContent" label={t('settings.imports.text')}>
                                <FormTextarea
                                    id="importContent"
                                    required
                                    rows={8}
                                    spellcheck={false}
                                    class="import-content"
                                    placeholder={t('settings.imports.text_placeholder')}
                                    value={content}
                                    onInput={(e) => setContent((e.target as HTMLTextAreaElement).value)}
                                />
                            </FormField>
                            <FormFooter>
                                <FormMessage type="error" message={error} />
                                <FormActions flush>
                                    <Button type="submit" disabled={loading || !content.trim()}>
                                        <IconText>
                                            <MagnifyIcon class="is-sm" />
                                            {loading ? t('settings.imports.parsing') : t('settings.imports.parse')}
                                        </IconText>
                                    </Button>
                                </FormActions>
                            </FormFooter>
                        </Form>
                    </Card>
                ) : (
                    <Card>
                        <CardTitle tight>
                            {t(
                                'settings.imports.found',
                                String(preview.accounts.length),
                                t(`settings.imports.format.${preview.format}`),
                            )}
                        </CardTitle>
                        <FormCheckbox
                            label={t('settings.imports.select_all')}
                            checked={selectedCount === preview.accounts.length}
                            onChange={(e) =>
                                setPreview({
                                    ...preview,
                                    selected: preview.accounts.map(() => (e.target as HTMLInputElement).checked),
                                })
                            }
                        />
                        <ul class="import-list">
                            {preview.accounts.map((account, index) => (
                                <li key={index}>
                                    <label class="import-item">
                                        <input
                                            type="checkbox"
                                            checked={preview.selected[index]}
                                            onChange={() => toggle(index)}
                                        />
                                        <AccountIcon service={account.service} icon={account.icon} />
                                        <span class="import-item-info">
                                            <span class="import-item-service">{account.service}</span>
                                            <span class="import-item-account">{account.account}</span>
                                        </span>
                                        <span class="import-item-type">{account.otpType.toUpperCase()}</span>
                                        {account.isDuplicate && <Badge>{t('settings.imports.duplicate')}</Badge>}
                                    </label>
                                </li>
                            ))}
                        </ul>
                        <Form onSubmit={handleImport}>
                            {groups.length > 0 && (
                                <FormField id="importGroup" label={t('settings.imports.group')}>
                                    <FormSelect
                                        id="importGroup"
                                        value={groupId}
                                        onChange={(e) => setGroupId((e.target as HTMLSelectElement).value)}
                                    >
                                        <option value="">{t('account_form.group_none')}</option>
                                        {groups.map((group) => (
                                            <option key={group.id} value={group.id}>
                                                {group.name}
                                            </option>
                                        ))}
                                    </FormSelect>
                                </FormField>
                            )}
                            <FormMessage type="error" message={error} />
                            <FormActions>
                                <button type="button" class="form-link" onClick={() => setPreview(null)}>
                                    {t('settings.imports.reset')}
                                </button>
                                <Button type="submit" disabled={loading || selectedCount === 0}>
                                    <IconText>
                                        <ImportIcon class="is-sm" />
                                        {loading
                                            ? t('settings.imports.importing')
                                            : t('settings.imports.submit', String(selectedCount))}
                                    </IconText>
                                </Button>
                            </FormActions>
                        </Form>
                    </Card>
                )}
            </Page>

            {scanOpen && <QrScannerDialog onResult={handleScan} onClose={() => setScanOpen(false)} />}
        </SettingsLayout>
    );
}
