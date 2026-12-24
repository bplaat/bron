/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { useState } from 'preact/hooks';
import { type Playlist, type Report } from '../../src-gen/api.ts';
import { navigate } from '../navigation.ts';
import { errorText, t } from '../services/i18n.service.ts';
import { savePlaylist } from '../services/playlists.service.ts';
import { showToast } from '../services/toast.service.ts';
import { Dialog } from './dialog.tsx';
import { SubmitButton, TextField } from './form.tsx';

interface PlaylistDialogProps {
    // Absent to create a playlist
    playlist?: Playlist;
    // First tracks of a new playlist, without them it is opened after creating it
    trackIds?: string[];
    onSaved?: (playlist: Playlist) => void;
    onClose: () => void;
}

export function PlaylistDialog({ playlist, trackIds, onSaved, onClose }: PlaylistDialogProps) {
    const [name, setName] = useState(playlist?.name ?? '');
    const [isPublic, setPublic] = useState(playlist?.public ?? false);
    const [report, setReport] = useState<Report | null>(null);
    const [loading, setLoading] = useState(false);

    async function handleSubmit() {
        setLoading(true);
        const result = await savePlaylist(playlist?.id ?? null, { name: name.trim(), public: isPublic, trackIds });
        setLoading(false);
        setReport(result.report);
        if (!result.data) {
            if (!result.report?.['name']) showToast(t('app.save_error'), { error: true });
            return;
        }
        onClose();
        onSaved?.(result.data);
        if (trackIds) showToast(t('playlist.added', result.data.name));
        else if (!playlist) navigate(`/playlists/${result.data.id}`);
    }

    return (
        <Dialog
            title={t(playlist ? 'playlist.edit' : 'playlist.create')}
            onClose={onClose}
            onSubmit={handleSubmit}
            footer={
                <>
                    <button class="button" type="button" onClick={onClose}>
                        {t('app.cancel')}
                    </button>
                    <SubmitButton loading={loading} disabled={loading || name.trim() === ''}>
                        {t(playlist ? 'app.save' : 'app.create')}
                    </SubmitButton>
                </>
            }
        >
            <TextField
                id="playlist-name"
                label={t('playlist.name')}
                error={errorText(report, 'name')}
                required
                autocomplete="off"
                value={name}
                onValue={setName}
            />
            <label class="checkbox">
                <input
                    type="checkbox"
                    checked={isPublic}
                    onChange={(event) => setPublic(event.currentTarget.checked)}
                />{' '}
                {t('playlist.public_label')}
            </label>
        </Dialog>
    );
}
