/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { Dialog, FormMessage, IconText, SecondaryButton, UploadIcon } from 'plaatui';
import { useEffect, useRef, useState } from 'preact/hooks';
import { decodeQr, decodeQrFile } from '../qr.ts';
import { t } from '../services/i18n.service.ts';
import './qr-scanner-dialog.css';

// Scans a QR code with the camera, or from an uploaded image when there is no camera
export function QrScannerDialog({ onResult, onClose }: { onResult: (text: string) => void; onClose: () => void }) {
    const videoRef = useRef<HTMLVideoElement>(null);
    const fileInputRef = useRef<HTMLInputElement>(null);
    const [error, setError] = useState<string | null>(null);
    const [cameraFailed, setCameraFailed] = useState(false);

    useEffect(() => {
        let stream: MediaStream | null = null;
        let frame = 0;
        let stopped = false;

        function scan() {
            const video = videoRef.current;
            if (stopped || !video) return;
            const text = decodeQr(video, video.videoWidth, video.videoHeight);
            if (text) onResult(text);
            else frame = requestAnimationFrame(scan);
        }

        (async () => {
            try {
                stream = await navigator.mediaDevices.getUserMedia({ video: { facingMode: 'environment' } });
                // Closed while the browser asked for permission
                if (stopped) {
                    for (const track of stream.getTracks()) track.stop();
                    return;
                }
                videoRef.current!.srcObject = stream;
                await videoRef.current!.play();
                scan();
            } catch {
                if (!stopped) setCameraFailed(true);
            }
        })();

        return () => {
            stopped = true;
            cancelAnimationFrame(frame);
            for (const track of stream?.getTracks() ?? []) track.stop();
        };
    }, []);

    async function handleFile(event: Event) {
        const input = event.target as HTMLInputElement;
        const file = input.files?.[0];
        input.value = '';
        if (!file) return;
        const text = await decodeQrFile(file).catch(() => null);
        if (text) onResult(text);
        else setError(t('qr.no_code'));
    }

    return (
        <Dialog closeLabel={t('dialog.close')} title={t('qr.title')} onClose={onClose}>
            {cameraFailed ? (
                <p class="modal-text">{t('qr.camera_error')}</p>
            ) : (
                <div class="qr-scanner">
                    <video ref={videoRef} class="qr-scanner-video" muted playsInline />
                    <div class="qr-scanner-frame" />
                    <p class="qr-scanner-hint">{t('qr.scanning')}</p>
                </div>
            )}
            <FormMessage type="error" message={error} />
            <div class="qr-scanner-upload">
                <input ref={fileInputRef} type="file" accept="image/*" hidden onChange={handleFile} />
                <SecondaryButton type="button" onClick={() => fileInputRef.current?.click()}>
                    <IconText>
                        <UploadIcon class="is-sm" />
                        {t('qr.upload')}
                    </IconText>
                </SecondaryButton>
            </div>
        </Dialog>
    );
}
