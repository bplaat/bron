/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import {
    ArrowLeftIcon,
    DeleteIcon,
    IconButton,
    LoadingText,
    PackageDownIcon,
    PackageUpIcon,
    PinIcon,
    RestoreIcon,
    showToast,
} from 'plaatui';
import { useEffect, useRef, useState } from 'preact/hooks';
import { useLocation, useParams } from 'wouter-preact';
import { type Note, type NoteColor, type NoteUpdateBody } from '../../../src-gen/api.ts';
import { ColorPicker } from '../../components/color-picker.tsx';
import { PlaatNotesNavbar } from '../../components/navbar.tsx';
import { NoteEditorCard } from '../../components/note-editor-card.tsx';
import { formatDate, t } from '../../services/i18n.service.ts';
import { createNote, fetchNote, updateNote } from '../../services/notes.service.ts';
import { NotFound } from '../notfound.tsx';
import './show.css';

function hasMeaningfulBody(body: string): boolean {
    return body.replace(/<br\s*\/?>/gi, '').trim().length > 0;
}

function noteTitle(note: Note): string {
    return `PlaatNotes - ${note.title || note.body.slice(0, 40)}`;
}

export function NotesShow() {
    const { note_id } = useParams<{ note_id?: string }>();
    const [, navigate] = useLocation();
    const isNew = !note_id;

    const [isLoading, setIsLoading] = useState(!isNew);
    const [notFound, setNotFound] = useState(false);
    const [title, setTitle] = useState('');
    const [body, setBody] = useState('');
    const [isPinned, setIsPinned] = useState(false);
    const [color, setColor] = useState<NoteColor>('default');
    const [isArchived, setIsArchived] = useState(false);
    const [isTrashed, setIsTrashed] = useState(false);
    const [saveStatus, setSaveStatus] = useState<'idle' | 'saving' | 'saved' | 'error'>('idle');

    const noteRef = useRef<Note | null>(null);
    // The latest input, `dirty` until it is stored
    const draft = useRef<{ title: string; body: string; color: NoteColor; isPinned: boolean }>({
        title: '',
        body: '',
        color: 'default',
        isPinned: false,
    });
    const dirty = useRef(false);
    const mounted = useRef(true);
    const lastSave = useRef<Promise<boolean>>(Promise.resolve(true));
    const saveTimeout = useRef<ReturnType<typeof setTimeout> | null>(null);
    const savedTimer = useRef<ReturnType<typeof setTimeout> | null>(null);

    useEffect(() => {
        if (isNew) {
            document.title = `PlaatNotes - ${t('page.create')}`;
            return;
        }
        // A note that was just created here only got its URL, the editor is ahead of the server
        if (noteRef.current?.id === note_id) {
            document.title = noteTitle(noteRef.current);
            return;
        }
        void (async () => {
            document.title = `PlaatNotes - ${t('page.note_loading')}`;
            const loaded = await fetchNote(note_id!);
            if (!loaded) {
                setNotFound(true);
                return;
            }
            noteRef.current = loaded;
            draft.current = {
                title: loaded.title || '',
                body: loaded.body,
                color: loaded.color,
                isPinned: loaded.isPinned,
            };
            setTitle(loaded.title || '');
            setBody(loaded.body);
            setColor(loaded.color);
            setIsPinned(loaded.isPinned);
            setIsArchived(loaded.isArchived);
            setIsTrashed(loaded.isTrashed);
            setIsLoading(false);
            document.title = noteTitle(loaded);
        })();
    }, [note_id]);

    // Flush pending save on unmount
    useEffect(() => {
        return () => {
            mounted.current = false;
            if (dirty.current) void save();
            if (savedTimer.current) clearTimeout(savedTimer.current);
        };
    }, []);

    async function storeDraft(changes: Partial<NoteUpdateBody>): Promise<boolean> {
        const { title, body, color, isPinned } = draft.current;
        dirty.current = false;
        if (noteRef.current) {
            const saved = await updateNote(noteRef.current, { title, body, color, isPinned, ...changes });
            if (saved) noteRef.current = saved;
            else dirty.current = true;
            return saved !== null;
        }
        if (!hasMeaningfulBody(body)) return true;
        const created = await createNote({ title: title || undefined, body, color, isPinned });
        if (!created) {
            dirty.current = true;
            return false;
        }
        noteRef.current = created;
        if (mounted.current) window.history.replaceState(null, '', `/notes/${created.id}`);
        return true;
    }

    // Saves run one by one with the latest input, so a slow create never makes a second note
    async function save(changes: Partial<NoteUpdateBody> = {}): Promise<boolean> {
        if (saveTimeout.current) clearTimeout(saveTimeout.current);
        saveTimeout.current = null;
        lastSave.current = lastSave.current.then(() => storeDraft(changes));
        const ok = await lastSave.current;
        if (!mounted.current) return ok;
        if (savedTimer.current) clearTimeout(savedTimer.current);
        if (!ok) {
            setSaveStatus('error');
        } else if (!dirty.current) {
            setSaveStatus(noteRef.current ? 'saved' : 'idle');
            savedTimer.current = setTimeout(() => setSaveStatus('idle'), 2000);
        }
        return ok;
    }

    function scheduleSave() {
        dirty.current = true;
        setSaveStatus('saving');
        if (savedTimer.current) clearTimeout(savedTimer.current);
        if (saveTimeout.current) clearTimeout(saveTimeout.current);
        saveTimeout.current = setTimeout(() => void save(), 600);
    }

    function handleTitleInput(newTitle: string) {
        setTitle(newTitle);
        draft.current.title = newTitle;
        scheduleSave();
    }

    function handleBodyInput(newBody: string) {
        setBody(newBody);
        draft.current.body = newBody;
        scheduleSave();
    }

    async function handlePin() {
        const newIsPinned = !isPinned;
        setIsPinned(newIsPinned);
        draft.current.isPinned = newIsPinned;
        if (noteRef.current) await save();
    }

    function handleColor(newColor: NoteColor) {
        setColor(newColor);
        draft.current.color = newColor;
        if (noteRef.current) void save();
    }

    // Archiving or trashing goes back to the notes, with an undo in the toast
    async function moveNote(changes: Partial<NoteUpdateBody>, message: string, undo: Partial<NoteUpdateBody>) {
        if (!(await save(changes))) return;
        const note = noteRef.current!;
        navigate(isArchived ? '/archive' : '/');
        showToast(message, {
            action: {
                label: t('note.undo'),
                onClick: () =>
                    void updateNote(note, undo).then((restored) => restored && navigate(`/notes/${note.id}`)),
            },
        });
    }

    async function handleArchive() {
        if (isArchived) {
            if (await save({ isArchived: false })) navigate('/');
            return;
        }
        await moveNote({ isArchived: true }, t('note.archived'), { isArchived: false, isPinned: isPinned });
    }

    async function handleTrash() {
        if (isTrashed) {
            if (await save({ isTrashed: false })) navigate('/trash');
            return;
        }
        await moveNote({ isTrashed: true }, t('note.trashed'), { isTrashed: false });
    }

    if (notFound) return <NotFound />;

    if (isLoading) {
        return (
            <div class="layout">
                <PlaatNotesNavbar />
                <LoadingText initial>{t('app.loading')}</LoadingText>
            </div>
        );
    }

    return (
        <div class="note-show">
            <PlaatNotesNavbar />
            <main class="note-show-main">
                <div class="note-show-header">
                    <IconButton
                        onClick={() => navigate(isArchived ? '/archive' : isTrashed ? '/trash' : '/')}
                        class="has-text-muted"
                        title={t('notes_show.back')}
                    >
                        <ArrowLeftIcon class="is-md" />
                    </IconButton>
                    <h1 class="note-show-title">{isNew ? t('notes_create.heading') : t('notes_show.heading')}</h1>
                    <div class="spacer" />
                    <IconButton
                        onClick={handlePin}
                        class={isPinned ? 'is-active' : 'has-text-muted'}
                        title={isPinned ? t('note.unpin') : t('note.pin')}
                    >
                        <PinIcon class="is-md" />
                    </IconButton>
                    <ColorPicker
                        value={color}
                        onChange={handleColor}
                        class="button is-icon has-text-muted"
                        iconClass="is-md"
                    />
                    {!isNew && (
                        <>
                            <IconButton
                                onClick={handleArchive}
                                class={isArchived ? 'is-active' : 'has-text-muted'}
                                title={isArchived ? t('note.unarchive') : t('note.archive')}
                            >
                                {isArchived ? <PackageUpIcon class="is-md" /> : <PackageDownIcon class="is-md" />}
                            </IconButton>
                            <IconButton
                                onClick={handleTrash}
                                class={isTrashed ? 'is-active-danger' : 'has-text-muted'}
                                title={isTrashed ? t('note.restore') : t('note.trash')}
                            >
                                {isTrashed ? <RestoreIcon class="is-md" /> : <DeleteIcon class="is-md" />}
                            </IconButton>
                        </>
                    )}
                </div>

                <NoteEditorCard
                    color={color}
                    title={title}
                    onTitleInput={handleTitleInput}
                    titlePlaceholder={isNew ? t('notes_create.title_placeholder') : t('notes_show.title_placeholder')}
                    body={body}
                    onBodyInput={handleBodyInput}
                    bodyPlaceholder={isNew ? t('notes_create.body_placeholder') : t('notes_show.body_placeholder')}
                    autoFocus={isNew}
                    footer={
                        <p class="save-status">
                            {saveStatus === 'saving' && <span class="is-saving">{t('notes_show.saving')}</span>}
                            {saveStatus === 'saved' && <span class="is-saved">{t('notes_show.saved')}</span>}
                            {saveStatus === 'error' && <span class="is-error">{t('notes_show.save_error')}</span>}
                            {saveStatus === 'idle' &&
                                noteRef.current &&
                                t('notes_show.last_updated', formatDate(noteRef.current.updatedAt))}
                        </p>
                    }
                />
            </main>
        </div>
    );
}
