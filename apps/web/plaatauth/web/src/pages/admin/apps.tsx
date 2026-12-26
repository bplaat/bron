/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import {
    Badge,
    Button,
    Card,
    CheckIcon,
    ConfirmDialog,
    ContentCopyIcon,
    ContentSaveIcon,
    copyText,
    DeleteOutlineIcon,
    Dialog,
    EmptyState,
    Form,
    FormActions,
    FormCheckbox,
    FormField,
    FormInput,
    FormMessage,
    FormRow,
    FormSelect,
    FormTextarea,
    IconText,
    ImageOutlineIcon,
    LinkIcon,
    LoadingText,
    Page,
    PageTitle,
    PencilIcon,
    PlusIcon,
    readIconFile,
    RefreshIcon,
    SecondaryButton,
    showToast,
    SmallIconButton,
    Table,
    withScheme,
} from 'plaatui';
import { useEffect, useRef, useState } from 'preact/hooks';
import {
    type App,
    type AppBody,
    type AppKind,
    type AppSecretResponse,
    type Group,
    type Report,
    type SubjectMode,
    type User,
} from '../../../src-gen/api.ts';
import { AdminLayout } from '../../components/admin-layout.tsx';
import { AppIcon } from '../../components/app-icon.tsx';
import { MemberPicker } from '../../components/member-picker.tsx';
import {
    createApp,
    deleteApp,
    listApps,
    listGroups,
    listUsers,
    regenerateAppSecret,
    setAppIcon,
    updateApp,
} from '../../services/admin.service.ts';
import { errorText, t } from '../../services/i18n.service.ts';

const MAX_ICON_SIZE = 256 * 1024;

const EMPTY_FORM: AppBody = {
    slug: '',
    name: '',
    kind: 'oidc',
    launchUrl: '',
    category: '',
    publicClient: false,
    redirectUris: [],
    subjectMode: 'user_id',
    host: '',
    groupIds: [],
    userIds: [],
};

function formFromApp(app: App): AppBody {
    return {
        slug: app.slug,
        name: app.name,
        kind: app.kind,
        launchUrl: app.launchUrl ?? '',
        category: app.category ?? '',
        publicClient: app.publicClient,
        redirectUris: app.redirectUris,
        subjectMode: app.subjectMode,
        host: app.host ?? '',
        groupIds: app.groupIds,
        userIds: app.userIds,
    };
}

// Empty optional fields are left out, kind specific fields only go with their kind
function bodyFromForm(form: AppBody): AppBody {
    const oidc = form.kind === 'oidc';
    return {
        ...form,
        launchUrl: withScheme(form.launchUrl ?? '') || undefined,
        category: form.category || undefined,
        publicClient: oidc && form.publicClient,
        redirectUris: oidc ? form.redirectUris.map(withScheme).filter(Boolean) : [],
        host: oidc ? undefined : form.host || undefined,
    };
}

function CopyField({ id, label, value }: { id: string; label: string; value: string }) {
    return (
        <FormField id={id} label={label}>
            <FormRow>
                <FormInput id={id} type="text" readOnly value={value} />
                <SmallIconButton
                    type="button"
                    title={t('admin.apps.copy')}
                    onClick={async () => {
                        if (await copyText(value)) showToast(t('admin.apps.copied'));
                        else showToast(t('app.copy_failed'), { error: true });
                    }}
                >
                    <ContentCopyIcon class="is-sm" />
                </SmallIconButton>
            </FormRow>
        </FormField>
    );
}

function CredentialsDialog({ result, onClose }: { result: AppSecretResponse; onClose: () => void }) {
    return (
        <Dialog closeLabel={t('dialog.close')} title={t('admin.apps.credentials')} onClose={onClose}>
            <p class="help">{t('admin.apps.credentials_help')}</p>
            <CopyField id="issuer" label={t('admin.apps.issuer')} value={window.location.origin} />
            <CopyField id="clientId" label={t('admin.apps.client_id')} value={result.app.clientId ?? ''} />
            {result.clientSecret && (
                <CopyField id="clientSecret" label={t('admin.apps.client_secret')} value={result.clientSecret} />
            )}
            <FormActions flush>
                <Button type="button" onClick={onClose}>
                    <IconText>
                        <CheckIcon class="is-sm" />
                        {t('admin.apps.done')}
                    </IconText>
                </Button>
            </FormActions>
        </Dialog>
    );
}

export function AdminApps() {
    const [apps, setApps] = useState<App[] | null>(null);
    const [groups, setGroups] = useState<Group[]>([]);
    const [users, setUsers] = useState<User[]>([]);
    const [editing, setEditing] = useState<App | 'new' | null>(null);
    const [form, setForm] = useState<AppBody>(EMPTY_FORM);
    const [report, setReport] = useState<Report | null>(null);
    const [credentials, setCredentials] = useState<AppSecretResponse | null>(null);
    const [confirm, setConfirm] = useState<{ kind: 'delete' | 'secret'; app: App } | null>(null);
    const iconInput = useRef<HTMLInputElement>(null);
    const iconApp = useRef<App | null>(null);

    useEffect(() => {
        document.title = `PlaatAuth - ${t('admin.apps.heading')}`;
        void listApps().then(setApps);
        void listGroups().then(setGroups);
        void listUsers().then(setUsers);
    }, []);

    function replaceApp(app: App) {
        setApps((as) => as!.map((a) => (a.id === app.id ? app : a)));
    }

    function open(app: App | 'new') {
        setForm(app === 'new' ? EMPTY_FORM : formFromApp(app));
        setReport(null);
        setEditing(app);
    }

    async function handleSubmit(e: SubmitEvent) {
        e.preventDefault();
        const body = bodyFromForm(form);
        const { data, report } = editing === 'new' ? await createApp(body) : await updateApp((editing as App).id, body);
        if (!data) {
            setReport(report ?? {});
            return;
        }
        if (editing === 'new') {
            setApps((as) => [...(as ?? []), data.app]);
        } else {
            replaceApp(data.app);
        }
        setEditing(null);
        // A new secret is only shown once
        if (data.clientSecret || (editing === 'new' && data.app.kind === 'oidc')) setCredentials(data);
    }

    async function doConfirm() {
        if (!confirm) return;
        const { kind, app } = confirm;
        setConfirm(null);
        if (kind === 'delete' && (await deleteApp(app.id))) {
            setApps((as) => as!.filter((a) => a.id !== app.id));
        }
        if (kind === 'secret') {
            const { data } = await regenerateAppSecret(app.id);
            if (data) setCredentials(data);
        }
    }

    function pickIcon(app: App) {
        iconApp.current = app;
        iconInput.current!.value = '';
        iconInput.current!.click();
    }

    async function handleIconFile(e: Event) {
        const file = (e.target as HTMLInputElement).files?.[0];
        const app = iconApp.current;
        if (!file || !app) return;
        try {
            const { data } = await setAppIcon(app.id, await readIconFile(file, MAX_ICON_SIZE));
            if (!data) throw new Error('Upload failed');
            replaceApp(data);
        } catch {
            showToast(t('error.icon_invalid', '256'), { error: true });
        }
    }

    const set = (patch: Partial<AppBody>) => setForm({ ...form, ...patch });
    const isOidc = form.kind === 'oidc';

    return (
        <AdminLayout>
            <Page size="wide">
                <div class="toolbar">
                    <PageTitle>{t('admin.apps.heading')}</PageTitle>
                    <Button onClick={() => open('new')}>
                        <IconText>
                            <PlusIcon class="is-sm" />
                            {t('admin.apps.create')}
                        </IconText>
                    </Button>
                </div>

                {apps === null && <LoadingText initial>{t('app.loading')}</LoadingText>}
                {apps?.length === 0 && (
                    <EmptyState icon={<LinkIcon class="is-huge" />} message={t('admin.apps.empty')} />
                )}
                {apps && apps.length > 0 && (
                    <Card clipped padded={false}>
                        <Table>
                            <thead>
                                <tr>
                                    <th>{t('admin.apps.col_name')}</th>
                                    <th class="col-hide-sm">{t('admin.apps.col_kind')}</th>
                                    <th class="col-hide-md">{t('admin.apps.col_target')}</th>
                                    <th class="cell-actions">{t('admin.col_actions')}</th>
                                </tr>
                            </thead>
                            <tbody>
                                {apps.map((app) => (
                                    <tr key={app.id}>
                                        <td>
                                            <div class="cell-name">
                                                <AppIcon app={app} size="tiny" />
                                                <span class="cell-name-text">{app.name}</span>
                                                <span class="has-text-subtle">{app.slug}</span>
                                            </div>
                                        </td>
                                        <td class="col-hide-sm">
                                            <Badge accent={app.kind === 'oidc'}>
                                                {t(`admin.apps.kind_${app.kind}`)}
                                            </Badge>
                                        </td>
                                        <td class="col-hide-md has-text-muted">
                                            {app.kind === 'oidc' ? app.redirectUris[0] : app.host}
                                        </td>
                                        <td>
                                            <div class="table-actions">
                                                <SmallIconButton
                                                    onClick={() => pickIcon(app)}
                                                    title={t('admin.apps.icon')}
                                                >
                                                    <ImageOutlineIcon class="is-sm" />
                                                </SmallIconButton>
                                                {app.kind === 'oidc' && !app.publicClient && (
                                                    <SmallIconButton
                                                        onClick={() => setConfirm({ kind: 'secret', app })}
                                                        title={t('admin.apps.regenerate_secret')}
                                                    >
                                                        <RefreshIcon class="is-sm" />
                                                    </SmallIconButton>
                                                )}
                                                <SmallIconButton onClick={() => open(app)} title={t('admin.apps.edit')}>
                                                    <PencilIcon class="is-sm" />
                                                </SmallIconButton>
                                                <SmallIconButton
                                                    onClick={() => setConfirm({ kind: 'delete', app })}
                                                    title={t('admin.apps.delete')}
                                                    class="hover-danger"
                                                >
                                                    <DeleteOutlineIcon class="is-sm" />
                                                </SmallIconButton>
                                            </div>
                                        </td>
                                    </tr>
                                ))}
                            </tbody>
                        </Table>
                    </Card>
                )}
                <input ref={iconInput} type="file" accept="image/png,image/jpeg" hidden onChange={handleIconFile} />
            </Page>

            {editing && (
                <Dialog
                    closeLabel={t('dialog.close')}
                    title={editing === 'new' ? t('admin.apps.create') : t('admin.apps.edit')}
                    onClose={() => setEditing(null)}
                >
                    <Form onSubmit={handleSubmit}>
                        <FormRow>
                            <FormField id="name" label={t('admin.apps.name')} error={errorText(report, 'name')}>
                                <FormInput
                                    id="name"
                                    type="text"
                                    required
                                    maxLength={128}
                                    value={form.name}
                                    onInput={(e) => set({ name: (e.target as HTMLInputElement).value })}
                                />
                            </FormField>
                            <FormField id="slug" label={t('admin.apps.slug')} error={errorText(report, 'slug')}>
                                <FormInput
                                    id="slug"
                                    type="text"
                                    required
                                    maxLength={64}
                                    pattern="[a-z0-9\-]+"
                                    value={form.slug}
                                    onInput={(e) => set({ slug: (e.target as HTMLInputElement).value })}
                                />
                            </FormField>
                        </FormRow>
                        <FormRow>
                            <FormField id="kind" label={t('admin.apps.kind')}>
                                <FormSelect
                                    id="kind"
                                    disabled={editing !== 'new'}
                                    value={form.kind}
                                    onChange={(e) => set({ kind: (e.target as HTMLSelectElement).value as AppKind })}
                                >
                                    <option value="oidc">{t('admin.apps.kind_oidc')}</option>
                                    <option value="forward_auth">{t('admin.apps.kind_forward_auth')}</option>
                                </FormSelect>
                            </FormField>
                            <FormField
                                id="category"
                                label={t('admin.apps.category')}
                                error={errorText(report, 'category')}
                            >
                                <FormInput
                                    id="category"
                                    type="text"
                                    maxLength={64}
                                    value={form.category}
                                    onInput={(e) => set({ category: (e.target as HTMLInputElement).value })}
                                />
                            </FormField>
                        </FormRow>
                        <FormField
                            id="launchUrl"
                            label={t('admin.apps.launch_url')}
                            error={errorText(report, 'launch_url')}
                        >
                            <FormInput
                                id="launchUrl"
                                inputMode="url"
                                autoCapitalize="off"
                                maxLength={2048}
                                placeholder={t('admin.apps.launch_url_help')}
                                value={form.launchUrl}
                                onInput={(e) => set({ launchUrl: (e.target as HTMLInputElement).value })}
                            />
                        </FormField>

                        {isOidc ? (
                            <>
                                <FormField
                                    id="redirectUris"
                                    label={t('admin.apps.redirect_uris')}
                                    error={errorText(report, 'redirect_uris')}
                                >
                                    <FormTextarea
                                        id="redirectUris"
                                        rows={3}
                                        required
                                        value={form.redirectUris.join('\n')}
                                        onInput={(e) =>
                                            set({ redirectUris: (e.target as HTMLTextAreaElement).value.split('\n') })
                                        }
                                    />
                                    <p class="help">{t('admin.apps.redirect_uris_help')}</p>
                                </FormField>
                                <FormField id="subjectMode" label={t('admin.apps.subject_mode')}>
                                    <FormSelect
                                        id="subjectMode"
                                        value={form.subjectMode}
                                        onChange={(e) =>
                                            set({ subjectMode: (e.target as HTMLSelectElement).value as SubjectMode })
                                        }
                                    >
                                        <option value="user_id">{t('admin.apps.subject_user_id')}</option>
                                        <option value="username">{t('admin.apps.subject_username')}</option>
                                    </FormSelect>
                                </FormField>
                                <FormCheckbox
                                    label={t('admin.apps.public_client')}
                                    disabled={editing !== 'new'}
                                    checked={form.publicClient}
                                    onChange={(e) => set({ publicClient: (e.target as HTMLInputElement).checked })}
                                />
                            </>
                        ) : (
                            <FormField id="host" label={t('admin.apps.host')} error={errorText(report, 'host')}>
                                <FormInput
                                    id="host"
                                    type="text"
                                    required
                                    maxLength={253}
                                    placeholder="app.example.com"
                                    value={form.host}
                                    onInput={(e) => set({ host: (e.target as HTMLInputElement).value })}
                                />
                            </FormField>
                        )}

                        <FormField
                            id="groups"
                            label={t('admin.apps.access_groups')}
                            error={errorText(report, 'group_ids')}
                        >
                            <MemberPicker
                                options={groups.map((g) => ({ id: g.id, label: g.name }))}
                                selected={form.groupIds}
                                empty={t('admin.groups.empty')}
                                onChange={(groupIds) => set({ groupIds })}
                            />
                        </FormField>
                        <FormField
                            id="users"
                            label={t('admin.apps.access_users')}
                            error={errorText(report, 'user_ids')}
                        >
                            <MemberPicker
                                options={users.map((u) => ({ id: u.id, label: `${u.name} (${u.username})` }))}
                                selected={form.userIds}
                                empty={t('admin.no_users')}
                                onChange={(userIds) => set({ userIds })}
                            />
                            <p class="help">{t('admin.apps.access_help')}</p>
                        </FormField>

                        <FormMessage type="error" message={report && t('form.errors_occurred')} />
                        <FormActions flush>
                            <SecondaryButton type="button" onClick={() => setEditing(null)}>
                                {t('dialog.cancel')}
                            </SecondaryButton>
                            <Button type="submit">
                                <IconText>
                                    <ContentSaveIcon class="is-sm" />
                                    {t('admin.save')}
                                </IconText>
                            </Button>
                        </FormActions>
                    </Form>
                </Dialog>
            )}

            {credentials && <CredentialsDialog result={credentials} onClose={() => setCredentials(null)} />}

            {confirm?.kind === 'delete' && (
                <ConfirmDialog
                    title={t('admin.apps.delete')}
                    message={t('admin.apps.confirm_delete')}
                    confirmLabel={t('admin.delete')}
                    cancelLabel={t('dialog.cancel')}
                    closeLabel={t('dialog.close')}
                    confirmText={confirm.app.slug}
                    typeToConfirmLabel={(value) => t('dialog.type_to_confirm', value)}
                    onConfirm={doConfirm}
                    onClose={() => setConfirm(null)}
                />
            )}
            {confirm?.kind === 'secret' && (
                <ConfirmDialog
                    title={t('admin.apps.regenerate_secret')}
                    message={t('admin.apps.confirm_regenerate')}
                    confirmLabel={t('admin.apps.regenerate')}
                    icon={<RefreshIcon class="is-sm" />}
                    cancelLabel={t('dialog.cancel')}
                    closeLabel={t('dialog.close')}
                    onConfirm={doConfirm}
                    onClose={() => setConfirm(null)}
                />
            )}
        </AdminLayout>
    );
}
