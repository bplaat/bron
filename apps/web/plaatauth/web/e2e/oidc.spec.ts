/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { Buffer } from 'node:buffer';
import { expect, test } from '@playwright/test';
import { login, loginAndWait } from './helpers.ts';

function authorizeUrl(baseURL: string, extra = '') {
    const params = new URLSearchParams({
        client_id: 'e2e-client',
        redirect_uri: `${baseURL}e2e/callback`,
        response_type: 'code',
        scope: 'openid profile email groups',
        state: 'e2e-state',
        nonce: 'e2e-nonce',
    });
    return `/oauth/authorize?${params}${extra}`;
}

test.describe('OIDC', () => {
    test('signs in to an app with the authorization code flow', async ({ page, baseURL }) => {
        await page.goto(authorizeUrl(baseURL!));
        await expect(page).toHaveTitle('PlaatAuth - Login');
        await login(page, 'test');

        await page.waitForURL(/\/e2e\/callback\?/);
        const callback = new URL(page.url());
        expect(callback.searchParams.get('state')).toBe('e2e-state');
        expect(callback.searchParams.get('iss')).toBe(baseURL!.replace(/\/$/, ''));

        const tokenRes = await page.request.post('/oauth/token', {
            headers: { Authorization: `Basic ${Buffer.from('e2e-client:e2e-secret').toString('base64')}` },
            form: {
                grant_type: 'authorization_code',
                code: callback.searchParams.get('code')!,
                redirect_uri: `${baseURL}e2e/callback`,
            },
        });
        expect(tokenRes.ok()).toBeTruthy();
        const tokens = await tokenRes.json();
        const claims = JSON.parse(Buffer.from(tokens.id_token.split('.')[1], 'base64url').toString());
        expect(claims.nonce).toBe('e2e-nonce');
        expect(claims.aud).toBe('e2e-client');
        expect(claims.groups).toEqual(['everyone']);

        const userinfo = await page.request.get('/oauth/userinfo', {
            headers: { Authorization: `Bearer ${tokens.access_token}` },
        });
        expect((await userinfo.json()).preferred_username).toBe('test');

        // The app shows up under connected apps, signing out of it ends its tokens
        await page.goto('/connected-apps');
        await expect(page.getByText('E2E App')).toBeVisible();
        await page.getByRole('button', { name: 'Sign out' }).click();
        await page.getByRole('dialog').getByRole('button', { name: 'Sign out' }).click();
        await expect(page.getByText("You're not signed in to any apps.")).toBeVisible();
        const revoked = await page.request.get('/oauth/userinfo', {
            headers: { Authorization: `Bearer ${tokens.access_token}` },
        });
        expect(revoked.status()).toBe(401);
    });

    test('an existing session skips the login', async ({ page, baseURL }) => {
        await loginAndWait(page, 'test');
        await page.goto(authorizeUrl(baseURL!));
        await page.waitForURL(/\/e2e\/callback\?code=/);
    });

    test('never redirects to an unknown redirect URI', async ({ page, baseURL }) => {
        const res = await page.goto(authorizeUrl(baseURL!).replace('e2e%2Fcallback', 'evil'));
        expect(res!.status()).toBe(400);
    });

    test('publishes a discovery document', async ({ page, baseURL }) => {
        const discovery = await (await page.request.get('/.well-known/openid-configuration')).json();
        expect(discovery.issuer).toBe(baseURL!.replace(/\/$/, ''));
        expect(discovery.authorization_endpoint).toBe(`${baseURL}oauth/authorize`);
    });

    test('ends the session with a confirmation', async ({ page, baseURL }) => {
        await loginAndWait(page, 'test');
        const params = new URLSearchParams({
            client_id: 'e2e-client',
            post_logout_redirect_uri: `${baseURL}e2e/logged-out`,
            state: 'bye',
        });
        await page.goto(`/oauth/logout?${params}`);
        await expect(page).toHaveTitle('PlaatAuth - Log out');
        await page.getByRole('button', { name: 'Sign out' }).click();
        await page.waitForURL(/\/e2e\/logged-out\?state=bye/);
    });
});
