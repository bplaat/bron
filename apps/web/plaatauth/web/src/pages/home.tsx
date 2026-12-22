/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { AppsIcon, EmptyState, LoadingText, Page, PageTitle, SectionLabel } from 'plaatui';
import { useEffect, useState } from 'preact/hooks';
import { type LauncherApp } from '../../src-gen/api.ts';
import { AppIcon } from '../components/app-icon.tsx';
import { AppLayout } from '../components/app-layout.tsx';
import { listLauncherApps } from '../services/account.service.ts';
import { t } from '../services/i18n.service.ts';
import './home.css';

function AppTile({ app }: { app: LauncherApp }) {
    return (
        <a class="app-tile" href={app.launchUrl} rel="noopener noreferrer">
            <AppIcon app={app} />
            <span class="app-tile-name">{app.name}</span>
        </a>
    );
}

export function Home() {
    const [apps, setApps] = useState<LauncherApp[] | null>(null);

    useEffect(() => {
        document.title = `PlaatAuth - ${t('page.apps')}`;
        void listLauncherApps().then(setApps);
    }, []);

    // Apps come sorted by category, group them in that order
    const categories = new Map<string, LauncherApp[]>();
    for (const app of apps ?? []) {
        const category = app.category ?? '';
        categories.set(category, [...(categories.get(category) ?? []), app]);
    }

    return (
        <AppLayout>
            <Page>
                <PageTitle>{t('home.heading')}</PageTitle>
                {apps === null && <LoadingText initial>{t('app.loading')}</LoadingText>}
                {apps?.length === 0 && <EmptyState icon={<AppsIcon class="is-huge" />} message={t('home.empty')} />}
                {[...categories].map(([category, apps]) => (
                    <section key={category} class="app-section">
                        {category && <SectionLabel>{category}</SectionLabel>}
                        <div class="app-grid">
                            {apps.map((app) => (
                                <AppTile key={app.id} app={app} />
                            ))}
                        </div>
                    </section>
                ))}
            </Page>
        </AppLayout>
    );
}
