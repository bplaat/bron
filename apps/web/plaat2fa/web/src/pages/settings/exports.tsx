/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import {
    Card,
    CardDescription,
    CardTitle,
    DownloadIcon,
    FormMessage,
    IconText,
    Page,
    PageTitle,
    SecondaryButton,
    showToast,
} from 'plaatui';
import { useEffect } from 'preact/hooks';
import { SettingsLayout } from '../../components/settings-layout.tsx';
import { downloadExport } from '../../services/accounts.service.ts';
import { t } from '../../services/i18n.service.ts';
import '../../components/list.css';

const FORMATS = [
    { format: '2fauth', key: 'twofauth' },
    { format: 'otpauth', key: 'otpauth' },
] as const;

export function SettingsExports() {
    useEffect(() => {
        document.title = `Plaat2FA - ${t('page.exports')}`;
    }, []);

    async function handleDownload(format: '2fauth' | 'otpauth') {
        if (!(await downloadExport(format))) showToast(t('form.errors_occurred'), { error: true });
    }

    return (
        <SettingsLayout>
            <Page size="narrow">
                <PageTitle>{t('settings.exports.heading')}</PageTitle>
                <div class="list is-large-gap">
                    <FormMessage type="error" message={t('settings.exports.warning')} />
                    {FORMATS.map(({ format, key }) => (
                        <Card key={format}>
                            <CardTitle tight>{t(`settings.exports.${key}.heading`)}</CardTitle>
                            <CardDescription>{t(`settings.exports.${key}.desc`)}</CardDescription>
                            <SecondaryButton onClick={() => handleDownload(format)}>
                                <IconText>
                                    <DownloadIcon class="is-sm" />
                                    {t('settings.exports.download')}
                                </IconText>
                            </SecondaryButton>
                        </Card>
                    ))}
                </div>
            </Page>
        </SettingsLayout>
    );
}
