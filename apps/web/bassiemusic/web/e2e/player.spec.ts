/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

/// <reference lib="dom" />

import { expect, type Page } from '@playwright/test';
import { type AlbumResponse, type Track } from '../src-gen/api.ts';
import { api, longestAlbum, pickFromMenu, player, signedIn, test, trackRows } from './helpers.ts';

const position = (page: Page) => player(page).getByRole('slider', { name: 'Position' });
const seconds = async (page: Page) => Number(await position(page).inputValue());
const title = (page: Page) => player(page).locator('.player-title strong');
const button = (page: Page, name: string) => player(page).getByRole('button', { name, exact: true });

test.describe('Player', () => {
    test.beforeEach(async ({ page, request, user }) => {
        const { album } = await longestAlbum(request, user);
        await page.goto(`/albums/${album.id}`);
    });

    test('plays, pauses, seeks and goes to the next track', async ({ page, request, user }) => {
        const { tracks } = await longestAlbum(request, user);
        await page.getByRole('main').getByRole('button', { name: 'Play', exact: true }).click();
        await expect(title(page)).toHaveText(tracks[0].title);
        await expect.poll(() => seconds(page)).toBeGreaterThan(0);

        await button(page, 'Pause').click();
        await expect(button(page, 'Play')).toBeVisible();
        await position(page).fill('3');
        await expect.poll(() => seconds(page)).toBe(3);
        await page.keyboard.press('Escape');
        await button(page, 'Play').click();
        await expect.poll(() => seconds(page)).toBeGreaterThan(3);

        await button(page, 'Next').click();
        await expect(title(page)).toHaveText(tracks[1].title);
        await button(page, 'Previous').click();
        await expect(title(page)).toHaveText(tracks[0].title);
    });

    test('counts a play and continues with the next track', async ({ page, request, user }) => {
        // The album with a short track in every format, not every browser plays its first one
        const { data } = await api<{ data: Track[] }>(request, user, '/api/tracks?q=Vorbis');
        const { tracks } = await api<AlbumResponse>(request, user, `/api/albums/${data[0].albumId}`);
        const index = tracks.findIndex((track) => track.id === data[0].id);
        await page.goto(`/albums/${data[0].albumId}`);
        const played = page.waitForResponse(/\/plays$/);
        await trackRows(page).nth(index).dblclick();
        await expect(title(page)).toHaveText(tracks[index].title);
        expect((await played).ok()).toBe(true);
        await expect(title(page)).toHaveText(tracks[index + 1].title);
        await page.getByRole('link', { name: 'History' }).click();
        await expect(trackRows(page).last()).toContainText(tracks[index].title);
    });

    test('starts the next track exactly at the end of the previous one', async ({ page, request, user }) => {
        // Remembers when the decoded tracks are started and stopped on the clock of the audio context
        await page.addInitScript(() => {
            const nodes: { at: number; offset: number; duration: number; stopped: boolean }[] = [];
            Object.assign(window, { nodes });
            const { start, stop } = AudioBufferSourceNode.prototype;
            const nodeInfo = new WeakMap<AudioScheduledSourceNode, (typeof nodes)[0]>();
            AudioBufferSourceNode.prototype.start = function (at = 0, offset = 0) {
                const info = {
                    at: at || this.context.currentTime,
                    offset,
                    duration: this.buffer!.duration,
                    stopped: false,
                };
                nodes.push(info);
                nodeInfo.set(this, info);
                start.call(this, at, offset);
            };
            AudioBufferSourceNode.prototype.stop = function () {
                nodeInfo.get(this)!.stopped = true;
                stop.call(this);
            };
        });
        type Nodes = { nodes: { at: number; offset: number; duration: number; stopped: boolean }[] };
        const nodes = () => page.evaluate(() => (window as unknown as Nodes).nodes);

        const { tracks } = await longestAlbum(request, user);
        await page.reload();
        await page.getByRole('main').getByRole('button', { name: 'Play', exact: true }).click();
        await expect.poll(() => seconds(page)).toBeGreaterThan(0);
        // Seeking and changing the queue start and stop the tracks again
        await position(page).fill(`${Math.floor(tracks[0].durationMs / 1000) - 4}`);
        await expect.poll(async () => (await nodes()).filter((node) => !node.stopped).length).toBe(2);
        await pickFromMenu(trackRows(page).nth(2), 'Play next');
        await expect(title(page)).toHaveText(tracks[2].title);
        const [current, next] = (await nodes()).filter((node) => !node.stopped);
        expect(next.at).toBeCloseTo(current.at + current.duration - current.offset, 5);
        expect(next.duration).toBeCloseTo(tracks[2].durationMs / 1000, 1);
        await expect.poll(() => seconds(page)).toBeGreaterThan(0);

        // The same for skipping, which does not wait for the end
        await button(page, 'Next').click();
        await expect(title(page)).toHaveText(tracks[1].title);
        await expect.poll(() => seconds(page)).toBeGreaterThan(0);
        await button(page, 'Pause').click();
        // Only the first track has ended by itself
        expect((await nodes()).filter((node) => !node.stopped)).toHaveLength(1);
    });

    test('shuffle plays every track once', async ({ page, request, user }) => {
        // Without the catalog tracks, which can't be played
        const tracks = (await longestAlbum(request, user)).tracks.filter((track) => track.available);
        await page.getByRole('main').getByRole('button', { name: 'Shuffle', exact: true }).click();
        await expect(button(page, 'Shuffle')).toHaveAttribute('aria-pressed', 'true');
        await page.goto('/queue');
        await expect(trackRows(page)).toHaveCount(tracks.length);
        const titles = await page.locator('.track-body .track-title strong').allTextContents();
        expect(titles.toSorted()).toEqual(tracks.map((track) => track.title).toSorted());
        await button(page, 'Next').click();
        await expect(title(page)).toHaveText(titles[1]);
        await button(page, 'Previous').click();
        await expect(title(page)).toHaveText(titles[0]);
    });

    test('adds to, removes from and clears the queue', async ({ page, request, user }) => {
        const { tracks } = await longestAlbum(request, user);
        const [a, b, c] = tracks.map((track) => track.title);
        await pickFromMenu(trackRows(page).nth(0), 'Add to queue');
        await pickFromMenu(trackRows(page).nth(1), 'Add to queue');
        await pickFromMenu(trackRows(page).nth(2), 'Play next');
        await button(page, 'Open queue').click();
        const titles = page.locator('.track-body .track-title strong');
        await expect(titles).toHaveText([a, c, b]);
        await pickFromMenu(trackRows(page).nth(1), 'Remove from queue');
        await expect(titles).toHaveText([a, b]);
        await page.getByRole('button', { name: 'Clear queue' }).click();
        await expect(page.getByText('Your queue is empty')).toBeVisible();
        await expect(player(page)).toHaveCount(0);
    });

    test('continues the queue after a reload, but not in another browser', async ({
        page,
        request,
        user,
        browser,
        baseURL,
    }) => {
        const { tracks } = await longestAlbum(request, user);
        await trackRows(page).nth(1).hover();
        await page
            .getByRole('button', { name: `Play ${tracks[1].title}`, exact: true })
            .first()
            .click();
        await button(page, 'Pause').click();
        await position(page).fill('4');
        await button(page, 'Repeat: off').click();
        await page.reload();
        await expect(title(page)).toHaveText(tracks[1].title);
        await expect(position(page)).toHaveValue('4');
        await expect(button(page, 'Repeat: all')).toBeVisible();
        await button(page, 'Play').click();
        await expect.poll(() => seconds(page)).toBeGreaterThan(4);
        const context = await browser.newContext({ baseURL, storageState: await signedIn(user, baseURL!) });
        const other = await context.newPage();
        await other.goto('/');
        await expect(other.getByRole('link', { name: 'Albums' }).first()).toBeVisible();
        await expect(player(other)).toHaveCount(0);
        await context.close();
    });

    test('works with the keyboard', async ({ page }) => {
        await page.getByRole('main').getByRole('button', { name: 'Play', exact: true }).click();
        await page.getByRole('main').focus();
        await page.keyboard.press('Space');
        await expect(button(page, 'Play')).toBeVisible();
        await page.keyboard.press('m');
        await expect(button(page, 'Unmute')).toBeVisible();
        await page.keyboard.press('r');
        await expect(button(page, 'Repeat: all')).toBeVisible();
        await page.keyboard.press('s');
        await expect(button(page, 'Shuffle')).toHaveAttribute('aria-pressed', 'true');

        await page.keyboard.press('/');
        await page.getByRole('searchbox').pressSequentially('s m');
        await expect(button(page, 'Unmute')).toBeVisible();
        await expect(button(page, 'Play')).toBeVisible();
    });

    test('stops with a message when files are missing', async ({ page }) => {
        await page.route(/\/api\/tracks\/[^/]+\/file/, (route) => route.fulfill({ status: 404 }));
        await page.getByRole('main').getByRole('button', { name: 'Play', exact: true }).click();
        await expect(page.getByText('Stopped, as several tracks in a row')).toBeVisible();
        await expect(button(page, 'Play')).toBeVisible();
    });

    test('continues when the connection is back', async ({ page }) => {
        await page.route(/\/api\/tracks\/[^/]+\/file/, (route) => route.abort());
        await page.getByRole('main').getByRole('button', { name: 'Play', exact: true }).click();
        await expect(page.getByText('Connection lost, trying again')).toBeVisible();
        await page.unroute(/\/api\/tracks\/[^/]+\/file/);
        await expect.poll(() => seconds(page)).toBeGreaterThan(0);
    });
});
