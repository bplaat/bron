/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import {
    BellOutlineIcon,
    Button,
    Card,
    CardTitle,
    CellphoneIcon,
    Chip,
    ChipGroup,
    CloseIcon,
    CloudUploadIcon,
    ContentCopyIcon,
    DeleteIcon,
    DownloadIcon,
    EmptyState,
    FileOutlineIcon,
    FormInput,
    FormTextarea,
    IconButton,
    IconText,
    LinkIcon,
    MessageTextOutlineIcon,
    MonitorIcon,
    Page,
    PageTitle,
    SectionLabel,
    SendIcon,
    showToast,
    TextButton,
    TrayIcon,
} from 'plaatui';
import { useEffect, useRef, useState } from 'preact/hooks';
import { type Device, type FileDrop } from '../../src-gen/api.ts';
import { AppLayout } from '../components/app-layout.tsx';
import {
    $dropsChanged,
    deleteDevice,
    deleteDrop,
    downloadDrop,
    type DropTarget,
    enablePush,
    ensureDevice,
    getDeviceId,
    getPushState,
    listReceivedDrops,
    listSentDrops,
    type PushState,
    sendFile,
    sendText,
    updateDevice,
} from '../services/drops.service.ts';
import { formatDate, t } from '../services/i18n.service.ts';
import './drops.css';

// The drops load again this often while the page is open, for browsers without push notifications
const REFRESH_INTERVAL = 15 * 1000;

function formatSize(size: number): string {
    if (size < 1024) return `${size} B`;
    const units = ['KB', 'MB', 'GB'];
    let value = size / 1024;
    let unit = 0;
    while (value >= 1024 && unit < units.length - 1) {
        value /= 1024;
        unit++;
    }
    return `${value.toFixed(value < 10 ? 1 : 0)} ${units[unit]}`;
}

function isLink(text: string): boolean {
    return /^https?:\/\/\S+$/.test(text.trim());
}

function DeviceIcon({ device }: { device: Device }) {
    return device.platform === 'android' ? <CellphoneIcon class="is-sm" /> : <MonitorIcon class="is-sm" />;
}

function DropRow({ drop, sent, onDelete }: { drop: FileDrop; sent: boolean; onDelete: (drop: FileDrop) => void }) {
    const text = drop.text;
    const Icon =
        text === undefined || text === null ? FileOutlineIcon : isLink(text) ? LinkIcon : MessageTextOutlineIcon;
    const who = sent ? drop.recipientName : drop.senderName;
    const device = sent ? drop.recipientDeviceName : drop.senderDeviceName;

    async function copy() {
        await navigator.clipboard.writeText(text!);
        showToast(t('drops.copied'));
    }

    return (
        <li class="drop-row" data-testid="drop-row">
            <div class="drop-row-icon">
                <Icon class="is-md" />
            </div>
            <div class="drop-row-body">
                {text ? <p class="drop-row-text">{text}</p> : <p class="drop-row-name">{drop.name}</p>}
                <p class="drop-row-meta">
                    {t(sent ? 'drops.to' : 'drops.from', device ? `${who} (${device})` : who)}
                    {!text && ` · ${formatSize(drop.size)}`}
                    {` · ${formatDate(drop.createdAt)}`}
                </p>
            </div>
            <div class="drop-row-actions">
                {!text && (
                    <IconButton
                        title={t('drops.download')}
                        onClick={async () =>
                            !(await downloadDrop(drop)) && showToast(t('drops.download_error'), { error: true })
                        }
                    >
                        <DownloadIcon class="is-sm" />
                    </IconButton>
                )}
                {text && isLink(text) && (
                    <a
                        class="button is-icon"
                        href={text.trim()}
                        target="_blank"
                        rel="noopener noreferrer"
                        title={t('drops.open')}
                    >
                        <LinkIcon class="is-sm" />
                    </a>
                )}
                {text && (
                    <IconButton title={t('drops.copy')} onClick={copy}>
                        <ContentCopyIcon class="is-sm" />
                    </IconButton>
                )}
                <IconButton class="has-text-muted" title={t('drops.delete')} onClick={() => onDelete(drop)}>
                    <DeleteIcon class="is-sm" />
                </IconButton>
            </div>
        </li>
    );
}

export function DropsPage() {
    const [devices, setDevices] = useState<Device[]>([]);
    const [received, setReceived] = useState<FileDrop[] | null>(null);
    const [sent, setSent] = useState<FileDrop[]>([]);
    const [files, setFiles] = useState<File[]>([]);
    const [text, setText] = useState('');
    const [target, setTarget] = useState<'all' | 'other' | string>('all');
    const [email, setEmail] = useState('');
    const [sending, setSending] = useState(false);
    const [progress, setProgress] = useState(0);
    const [dragging, setDragging] = useState(false);
    const [pushState, setPushState] = useState<PushState | null>(null);
    const [deviceName, setDeviceName] = useState('');
    const fileInputRef = useRef<HTMLInputElement>(null);

    const thisDevice = devices.find((device) => device.id === getDeviceId());
    const otherDevices = devices.filter((device) => device !== thisDevice);

    async function loadDrops() {
        const [receivedDrops, sentDrops] = await Promise.all([listReceivedDrops(), listSentDrops()]);
        setReceived(receivedDrops);
        setSent(sentDrops);
    }

    useEffect(() => {
        document.title = `PlaatNotes - ${t('page.drops')}`;
        void (async () => {
            const loaded = await ensureDevice();
            setDevices(loaded);
            const device = loaded.find((d) => d.id === getDeviceId());
            if (device) {
                setDeviceName(device.name);
                // A token that is allowed already is refreshed, Firebase can change it
                setPushState(await enablePush(device, false).catch(() => getPushState()));
            }
        })();
        void loadDrops();
        const interval = setInterval(
            () => document.visibilityState === 'visible' && void loadDrops(),
            REFRESH_INTERVAL,
        );
        return () => clearInterval(interval);
    }, []);

    useEffect(() => {
        if ($dropsChanged.value > 0) void loadDrops();
    }, [$dropsChanged.value]);

    // Pasted files and text go into the form
    useEffect(() => {
        function onPaste(event: ClipboardEvent) {
            const pasted = Array.from(event.clipboardData?.files ?? []);
            if (pasted.length === 0) return;
            event.preventDefault();
            setFiles((current) => [...current, ...pasted]);
        }
        document.addEventListener('paste', onPaste);
        return () => document.removeEventListener('paste', onPaste);
    }, []);

    function dropTarget(): DropTarget {
        if (target === 'all') return {};
        if (target === 'other') return { email: email.trim() };
        return { deviceId: target };
    }

    async function handleSend(event: SubmitEvent) {
        event.preventDefault();
        if (files.length === 0 && !text.trim()) return;
        if (target === 'other' && !email.trim()) return;
        setSending(true);
        const errors = new Set<string>();
        const to = dropTarget();
        for (const [index, file] of files.entries()) {
            const result = await sendFile(file, to, (fraction) => setProgress((index + fraction) / files.length));
            if ('error' in result) errors.add(result.error);
        }
        if (text.trim()) {
            const result = await sendText(text, to);
            if ('error' in result) errors.add(result.error);
        }
        setSending(false);
        setProgress(0);
        if (errors.size > 0) {
            const error = errors.has('not_found') ? 'not_found' : errors.has('too_large') ? 'too_large' : 'failed';
            showToast(t(`drops.error_${error}`), { error: true });
        } else {
            showToast(t('drops.sent'));
            setFiles([]);
            setText('');
        }
        void loadDrops();
    }

    async function handleDeleteDrop(drop: FileDrop) {
        if (!(await deleteDrop(drop))) return;
        setReceived((drops) => drops?.filter((d) => d.id !== drop.id) ?? null);
        setSent((drops) => drops.filter((d) => d.id !== drop.id));
    }

    async function handleRename(event: SubmitEvent) {
        event.preventDefault();
        if (!thisDevice || !deviceName.trim()) return;
        const updated = await updateDevice(thisDevice, deviceName.trim());
        if (updated) {
            setDevices((ds) => ds.map((d) => (d.id === updated.id ? updated : d)));
            showToast(t('drops.device_renamed'));
        }
    }

    async function handleRemoveDevice(device: Device) {
        if (!(await deleteDevice(device))) return;
        setDevices((ds) => ds.filter((d) => d.id !== device.id));
        if (target === device.id) setTarget('all');
    }

    async function handleEnablePush() {
        if (!thisDevice) return;
        try {
            setPushState(await enablePush(thisDevice, true));
        } catch {
            showToast(t('drops.push_error'), { error: true });
        }
    }

    return (
        <AppLayout>
            <Page
                onDragOver={(e: DragEvent) => {
                    if (!e.dataTransfer?.types.includes('Files')) return;
                    e.preventDefault();
                    setDragging(true);
                }}
                onDragLeave={(e: DragEvent) => e.relatedTarget === null && setDragging(false)}
                onDrop={(e: DragEvent) => {
                    e.preventDefault();
                    setDragging(false);
                    setFiles((current) => [...current, ...Array.from(e.dataTransfer?.files ?? [])]);
                }}
            >
                <PageTitle>{t('drops.heading')}</PageTitle>
                <p class="hint-text">{t('drops.description')}</p>

                <Card class="drop-send">
                    <form onSubmit={handleSend}>
                        <button
                            type="button"
                            class={`drop-zone${dragging ? ' is-dragging' : ''}`}
                            onClick={() => fileInputRef.current?.click()}
                        >
                            <CloudUploadIcon class="is-xl" />
                            <span>{t('drops.choose_files')}</span>
                        </button>
                        <input
                            ref={fileInputRef}
                            type="file"
                            multiple
                            hidden
                            data-testid="drop-file-input"
                            onChange={(e) => {
                                const input = e.target as HTMLInputElement;
                                setFiles((current) => [...current, ...Array.from(input.files ?? [])]);
                                input.value = '';
                            }}
                        />

                        {files.length > 0 && (
                            <ul class="drop-files">
                                {files.map((file, index) => (
                                    <li key={`${file.name}-${index}`}>
                                        <FileOutlineIcon class="is-sm" />
                                        <span class="drop-files-name">{file.name}</span>
                                        <span class="drop-files-size">{formatSize(file.size)}</span>
                                        <button
                                            type="button"
                                            class="drop-files-remove"
                                            title={t('drops.remove_file')}
                                            onClick={() => setFiles((fs) => fs.filter((_, i) => i !== index))}
                                        >
                                            <CloseIcon class="is-sm" />
                                        </button>
                                    </li>
                                ))}
                            </ul>
                        )}

                        <FormTextarea
                            class="drop-text"
                            rows={2}
                            placeholder={t('drops.text_placeholder')}
                            value={text}
                            onInput={(e) => setText((e.target as HTMLTextAreaElement).value)}
                        />

                        <p class="drop-label">{t('drops.send_to')}</p>
                        <ChipGroup>
                            <Chip active={target === 'all'} onClick={() => setTarget('all')}>
                                {t('drops.all_devices')}
                            </Chip>
                            {otherDevices.map((device) => (
                                <Chip
                                    key={device.id}
                                    active={target === device.id}
                                    onClick={() => setTarget(device.id)}
                                >
                                    <DeviceIcon device={device} />
                                    {device.name}
                                </Chip>
                            ))}
                            <Chip active={target === 'other'} onClick={() => setTarget('other')}>
                                {t('drops.someone_else')}
                            </Chip>
                        </ChipGroup>
                        {target === 'other' && (
                            <FormInput
                                class="drop-email"
                                type="email"
                                required
                                placeholder={t('drops.email_placeholder')}
                                value={email}
                                onInput={(e) => setEmail((e.target as HTMLInputElement).value)}
                            />
                        )}

                        <div class="drop-send-footer">
                            {sending && files.length > 0 && <progress class="drop-progress" max={1} value={progress} />}
                            <div class="spacer" />
                            <Button type="submit" disabled={sending || (files.length === 0 && !text.trim())}>
                                <IconText>
                                    <SendIcon class="is-sm" />
                                    {sending ? t('drops.sending') : t('drops.send')}
                                </IconText>
                            </Button>
                        </div>
                    </form>
                </Card>

                <section class="drop-section">
                    <SectionLabel>{t('drops.received')}</SectionLabel>
                    {received !== null && received.length === 0 && (
                        <EmptyState icon={<TrayIcon class="is-huge" />} message={t('drops.received_empty')} />
                    )}
                    {received && received.length > 0 && (
                        <ul class="drop-list">
                            {received.map((drop) => (
                                <DropRow key={drop.id} drop={drop} sent={false} onDelete={handleDeleteDrop} />
                            ))}
                        </ul>
                    )}
                </section>

                {sent.length > 0 && (
                    <section class="drop-section">
                        <SectionLabel>{t('drops.sent_heading')}</SectionLabel>
                        <ul class="drop-list">
                            {sent.map((drop) => (
                                <DropRow key={drop.id} drop={drop} sent onDelete={handleDeleteDrop} />
                            ))}
                        </ul>
                    </section>
                )}

                {thisDevice && (
                    <Card class="drop-section">
                        <CardTitle tight>{t('drops.devices')}</CardTitle>
                        <form class="drop-device-form" onSubmit={handleRename}>
                            <FormInput
                                aria-label={t('drops.device_name')}
                                value={deviceName}
                                maxLength={128}
                                onInput={(e) => setDeviceName((e.target as HTMLInputElement).value)}
                            />
                            <Button
                                type="submit"
                                disabled={!deviceName.trim() || deviceName.trim() === thisDevice.name}
                            >
                                {t('drops.rename')}
                            </Button>
                        </form>

                        {pushState === 'off' && (
                            <TextButton onClick={handleEnablePush}>
                                <BellOutlineIcon class="is-sm" />
                                {t('drops.push_enable')}
                            </TextButton>
                        )}
                        {pushState === 'on' && <p class="hint-text">{t('drops.push_on')}</p>}
                        {pushState === 'denied' && <p class="hint-text">{t('drops.push_denied')}</p>}

                        {otherDevices.length > 0 && (
                            <ul class="drop-devices">
                                {otherDevices.map((device) => (
                                    <li key={device.id}>
                                        <DeviceIcon device={device} />
                                        <span>{device.name}</span>
                                        <div class="spacer" />
                                        <IconButton
                                            class="has-text-muted"
                                            title={t('drops.remove_device')}
                                            onClick={() => handleRemoveDevice(device)}
                                        >
                                            <DeleteIcon class="is-sm" />
                                        </IconButton>
                                    </li>
                                ))}
                            </ul>
                        )}
                    </Card>
                )}
            </Page>
        </AppLayout>
    );
}
