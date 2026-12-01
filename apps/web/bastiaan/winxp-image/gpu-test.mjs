#!/usr/bin/env node
// The conformance test of the paravirtualized graphics adapter (guest/src/bin/v86gputest): prepares a copy of the
// site's disk with the test at logon, then boots it in a browser with Playwright, see web/e2e/gpu-test.spec.ts
// Usage: gpu-test.mjs [disk.img] [--capture] [Playwright options], out/site.img by default, in Chromium. With
// --capture the Direct3D commands of the cases the guest marks go to web/test/gpu/d3d/captures for the replay tests.

import { execFileSync, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';

const root = path.dirname(new URL(import.meta.url).pathname);
const args = process.argv.slice(2);
const source = path.resolve(args[0] && !args[0].startsWith('-') ? args.shift() : path.join(root, 'out/site.img'));
const capture = args.includes('--capture');
const image = path.join(root, 'out/test.img');
const captures = path.join(root, '../web/test/gpu/d3d/captures');

// A copy-on-write clone where the file system can
fs.copyFileSync(source, image, fs.constants.COPYFILE_FICLONE);
execFileSync(path.join(root, 'disk.mjs'), ['test', image], { stdio: 'inherit' });
if (capture) fs.mkdirSync(captures, { recursive: true });

const npm = process.platform === 'win32' ? 'npm.cmd' : 'npm';
const playwright = args.filter((arg) => arg !== '--capture');
const result = spawnSync(npm, ['run', 'test:e2e', '--', 'gpu-test', '--project=chromium', ...playwright], {
    cwd: path.join(root, '../web'),
    stdio: 'inherit',
    env: { ...process.env, GPU_TEST_DISK: image, ...(capture ? { GPU_TEST_CAPTURES: captures } : {}) },
});
fs.rmSync(image);
process.exit(result.status ?? 1);
