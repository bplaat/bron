/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { batch, useSignal } from '@preact/signals';
import {
    ArrowLeftIcon,
    DeleteIcon,
    IconButton,
    LoadingText,
    PackageDownIcon,
    PackageUpIcon,
    PinIcon,
    RestoreIcon,
    useTitle,
} from 'plaatui';
import { useEffect, useRef } from 'preact/hooks';
import { useLocation, useParams } from 'wouter-preact';
import { type Note, type NoteUpdateBody } from '../../../src-gen/api.ts';
import { PlaatNotesNavbar } from '../../components/navbar.tsx';
import { NoteEditorCard } from '../../components/note-editor-card.tsx';
import { formatDate, t } from '../../services/i18n.service.ts';
import { createNote, fetchNote, updateNote } from '../../services/notes.service.ts';
import { NotFound } from '../notfound.tsx';
import './show.css';

function hasMeaningfulBody(body: string): boolean {
    return body.replace(/<br\s*\/?>/gi, '').trim().length > 0;
}

// The name of a note in the window title
function noteName(note: Note): string {
    return note.title || note.body.slice(0, 40);
}

export function NotesShow() {
    const { note_id } = useParams<{ note_id?: string }>();
    const [, navigate] = useLocation();
    const isNew = !note_id;

    const note = useSignal<Note | null>(null);
    const isLoading = useSignal(!isNew);
    const notFound = useSignal(false);
    // The latest input, `dirty` until it is stored
    const title = useSignal('');
    const body = useSignal('');
    const isPinned = useSignal(false);
    const isArchived = useSignal(false);
    const isTrashed = useSignal(false);
    const saveStatus = useSignal<'idle' | 'saving' | 'saved' | 'error'>('idle');
    useTitle(isNew ? t('page.create') : note.value ? noteName(note.value) : t('page.note_loading'));

    const dirty = useRef(false);
    const mounted = useRef(true);
    const lastSave = useRef<Promise<boolean>>(Promise.resolve(true));
    const saveTimeout = useRef<ReturnType<typeof setTimeout> | null>(null);
    const savedTimer = useRef<ReturnType<typeof setTimeout> | null>(null);

    useEffect(() => {
        // A note that was just created here only got its URL, the editor is ahead of the server
        if (isNew || note.peek()?.id === note_id) return;
        void fetchNote(note_id!).then((loaded) => {
            if (!loaded) {
                notFound.value = true;
                return;
            }
            batch(() => {
                note.value = loaded;
                title.value = loaded.title || '';
                body.value = loaded.body;
                isPinned.value = loaded.isPinned;
                isArchived.value = loaded.isArchived;
                isTrashed.value = loaded.isTrashed;
                isLoading.value = false;
            });
        });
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
        const draft = { title: title.peek(), body: body.peek(), isPinned: isPinned.peek() };
        dirty.current = false;
        const current = note.peek();
        if (current) {
            const saved = await updateNote(current, { ...draft, ...changes });
            if (saved) note.value = saved;
            else dirty.current = true;
            return saved !== null;
        }
        if (!hasMeaningfulBody(draft.body)) return true;
        const created = await createNote({ ...draft, title: draft.title || undefined });
        if (!created) {
            dirty.current = true;
            return false;
        }
        note.value = created;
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
            saveStatus.value = 'error';
        } else if (!dirty.current) {
            saveStatus.value = note.peek() ? 'saved' : 'idle';
            savedTimer.current = setTimeout(() => (saveStatus.value = 'idle'), 2000);
        }
        return ok;
    }

    function scheduleSave() {
        dirty.current = true;
        saveStatus.value = 'saving';
        if (savedTimer.current) clearTimeout(savedTimer.current);
        if (saveTimeout.current) clearTimeout(saveTimeout.current);
        saveTimeout.current = setTimeout(() => void save(), 600);
    }

    function handleTitleInput(newTitle: string) {
        title.value = newTitle;
        scheduleSave();
    }

    function handleBodyInput(newBody: string) {
        body.value = newBody;
        scheduleSave();
    }

    async function handlePin() {
        isPinned.value = !isPinned.value;
        if (note.peek()) await save();
    }

    async function handleArchive() {
        if (await save({ isArchived: !isArchived.value })) navigate(isArchived.value ? '/' : '/archive');
    }

    async function handleTrash() {
        if (await save({ isTrashed: !isTrashed.value })) navigate(isTrashed.value ? '/' : '/trash');
    }

    if (notFound.value) return <NotFound />;

    if (isLoading.value) {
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
                        onClick={() => navigate(isArchived.value ? '/archive' : isTrashed.value ? '/trash' : '/')}
                        class="has-text-muted"
                        title={t('notes_show.back')}
                    >
                        <ArrowLeftIcon class="is-md" />
                    </IconButton>
                    <h1 class="note-show-title">{isNew ? t('notes_create.heading') : t('notes_show.heading')}</h1>
                    <div class="spacer" />
                    <IconButton
                        onClick={handlePin}
                        class={isPinned.value ? 'is-active' : 'has-text-muted'}
                        title={isPinned.value ? t('note.unpin') : t('note.pin')}
                    >
                        <PinIcon class="is-md" />
                    </IconButton>
                    {!isNew && (
                        <>
                            <IconButton
                                onClick={handleArchive}
                                class={isArchived.value ? 'is-active' : 'has-text-muted'}
                                title={isArchived.value ? t('note.unarchive') : t('note.archive')}
                            >
                                {isArchived.value ? <PackageUpIcon class="is-md" /> : <PackageDownIcon class="is-md" />}
                            </IconButton>
                            <IconButton
                                onClick={handleTrash}
                                class={isTrashed.value ? 'is-active-danger' : 'has-text-muted'}
                                title={isTrashed.value ? t('note.restore') : t('note.trash')}
                            >
                                {isTrashed.value ? <RestoreIcon class="is-md" /> : <DeleteIcon class="is-md" />}
                            </IconButton>
                        </>
                    )}
                </div>

                <NoteEditorCard
                    title={title.value}
                    onTitleInput={handleTitleInput}
                    titlePlaceholder={isNew ? t('notes_create.title_placeholder') : t('notes_show.title_placeholder')}
                    body={body.value}
                    onBodyInput={handleBodyInput}
                    bodyPlaceholder={isNew ? t('notes_create.body_placeholder') : t('notes_show.body_placeholder')}
                    autoFocus={isNew}
                    footer={
                        <p class="save-status">
                            {saveStatus.value === 'saving' && <span class="is-saving">{t('notes_show.saving')}</span>}
                            {saveStatus.value === 'saved' && <span class="is-saved">{t('notes_show.saved')}</span>}
                            {saveStatus.value === 'error' && <span class="is-error">{t('notes_show.save_error')}</span>}
                            {saveStatus.value === 'idle' &&
                                note.value &&
                                t('notes_show.last_updated', formatDate(note.value.updatedAt))}
                        </p>
                    }
                />
            </main>
        </div>
    );
}
