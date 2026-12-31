#!/usr/bin/env node
/*! Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca). */
/**
 * The backup leg end to end: a real headless Chrome runs web/backup-leg.ts as the M7886 turret 1 page, and a dry-run
 * Tap takes its WHIP into `wbs-webrtc-stn1`.
 *
 * Why: XTM.WBSps.ca#91 build step 5 ("turret pages open their backup leg automatically"). It checks the page code
 * itself (slot name, TURN read, the stereo answer, WHIP), not a copy of it.
 *
 * It starts its own dry-run Tap (WBS_DRY_RUN=1) on a spare port with its own ring folder and log, never :8467, and
 * a headless Chrome with a fake microphone, a fresh profile and no fixed debug port.
 *
 * Usage (from the XTM (Ward-Beck XTM console) root, which has the bundler):
 *   node SUB MODULE - WebRTC.WBSps.ca/test/backup-leg-chrome.mjs --tap-bin ../Ward-Beck-Audio-Tap/target/release/ward-beck-audio-tap
 * Passes when the Tap lists a WHIP session `stn1` writing `wbs-webrtc-stn1` with at least 50 Opus frames, live.
 */
import { spawn, execFileSync } from 'node:child_process';
import { mkdtempSync, writeFileSync, readFileSync, rmSync, existsSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { join, resolve, dirname } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const optionValue = (flag, fallback) => { const flagIndex = process.argv.indexOf(flag); return flagIndex > 0 ? process.argv[flagIndex + 1] : fallback; };
const bin = resolve(optionValue('--tap-bin', '../Ward-Beck-Audio-Tap/target/release/ward-beck-audio-tap'));
const chrome = optionValue('--chrome', '/usr/bin/google-chrome');
const here = dirname(fileURLToPath(import.meta.url));
const scratchFolder = mkdtempSync(join(process.env.TMPDIR || tmpdir(), 'wbs-webrtc-leg-'));
const free = () => new Promise((ok) => { const server = createServer().listen(0, '127.0.0.1', () => { const port = server.address().port; server.close(() => ok(port)); }); });
const sleep = (milliseconds) => new Promise((wake) => setTimeout(wake, milliseconds));
const kids = [];
const done = (code, message) => { console.log(message); kids.forEach((child) => { try { child.kill('SIGTERM'); } catch {} }); setTimeout(() => { rmSync(scratchFolder, { recursive: true, force: true }); process.exit(code); }, 300); };

// 1. The page code, bundled as it is in the XTM (web/backup-leg.ts and its import of src/core/tap-base).
writeFileSync(join(scratchFolder, 'entry.ts'), `import { openBackupLeg, slotOfPanel, stereoAnswer } from ${JSON.stringify(join(here, '../web/backup-leg.ts'))};\n(window as any).leg = { openBackupLeg, slotOfPanel, stereoAnswer };\n`);
execFileSync('npx', ['rolldown', join(scratchFolder, 'entry.ts'), '--format', 'iife', '--file', join(scratchFolder, 'leg.js')], { stdio: 'inherit' });

// 2. Pure checks of the two helpers, in node (the bundle is an IIFE on `window`).
globalThis.window = globalThis;
globalThis.location ??= { port: '', protocol: 'http:', hostname: '127.0.0.1', host: '127.0.0.1', origin: 'http://127.0.0.1' };
new Function(readFileSync(join(scratchFolder, 'leg.js'), 'utf8'))();
const { slotOfPanel, stereoAnswer } = globalThis.leg;
const expectEqual = (actual, expected, what) => { if (actual !== expected) done(1, `FAIL ${what}: ${JSON.stringify(actual)} != ${JSON.stringify(expected)}`); };
expectEqual(slotOfPanel('M7886.1'), 'stn1', 'M7886.1'); expectEqual(slotOfPanel('M494.8'), 'line8', 'M494.8'); expectEqual(slotOfPanel('M7880.3'), 'line3', 'M7880.3'); expectEqual(slotOfPanel('M460'), '', 'M460');
const answer = stereoAnswer('v=0\r\na=rtpmap:111 opus/48000/2\r\na=fmtp:111 minptime=10;useinbandfec=1\r\n');
expectEqual(/a=fmtp:111 [^\r]*stereo=1/.test(answer) && /maxaveragebitrate=128000/.test(answer) && /minptime=10/.test(answer), true, 'stereo answer');
expectEqual(/a=fmtp:111 stereo=1/.test(stereoAnswer('a=rtpmap:111 opus/48000/2\r\n')), true, 'stereo answer, no fmtp');
console.log('ok   slotOfPanel, stereoAnswer');

// 3. The page, served on loopback (a secure context, so the microphone is allowed).
const pagePort = await free(), tapPort = await free();
const html = `<!doctype html><script>${readFileSync(join(scratchFolder, 'leg.js'), 'utf8')}</script><script>leg.openBackupLeg('M7886.1', 'http://127.0.0.1:${tapPort}');</script>`;
createServer((_request, response) => { response.writeHead(200, { 'Content-Type': 'text/html' }); response.end(html); }).listen(pagePort, '127.0.0.1');

// 4. The dry-run Tap, alone, every control port on a free port of its own (Ember+, NMOS (Networked Media Open Specifications), ST 2138, RPC (Remote Procedure Call), OSC (Open Sound Control), SNMP (Simple Network Management Protocol) and so on), so
// that a live Tap keeps its own (Tap #69): the list is the Tap repository's host/tests/test-tap-ports.mjs.
const helper = [join(dirname(bin), '../../host/tests/test-tap-ports.mjs'), join(here, '../../../host/tests/test-tap-ports.mjs')].find(existsSync);
if (!helper) { console.log('no Ward-Beck-Audio-Tap host/tests/test-tap-ports.mjs beside the Tap binary (--tap-bin <Tap repo>/target/release/ward-beck-audio-tap)'); process.exit(2); }
const { tapPortEnvironment } = await import(pathToFileURL(helper).href);
const tap = spawn('nice', ['-n', '19', bin, '--no-browser'], {
  env: { ...process.env, ...(await tapPortEnvironment()), WBS_DRY_RUN: '1', WBS_PORT: String(tapPort), WBS_PANEL_PORTS: '0', WBS_NO_BROWSER: '1', WBS_IDLE_SECS: '0',
    WBS_SHM_BASE: join(scratchFolder, 'mxl'), WBS_LOG_FILE: join(scratchFolder, 'tap.log'), WBS_ALLOW_ORIGINS: `http://127.0.0.1:${pagePort}`, WBS_PROCESSES: 'one', WBS_MXL_IP: '127.0.0.1' },
  stdio: 'ignore',
});
kids.push(tap);
const api = async () => { try { return await (await fetch(`http://127.0.0.1:${tapPort}/api/webrtc`)).json(); } catch { return null; } };
for (let attempt = 0; attempt < 300 && !(await api()); attempt++) await sleep(100);
if (!(await api())) done(1, 'FAIL the dry-run Tap did not answer /api/webrtc');

// 5. Headless Chrome with a fake microphone opens the page.
kids.push(spawn(chrome, ['--headless=new', `--user-data-dir=${join(scratchFolder, 'profile')}`, '--use-fake-device-for-media-stream', '--use-fake-ui-for-media-stream',
  '--no-first-run', '--no-default-browser-check', '--autoplay-policy=no-user-gesture-required', `http://127.0.0.1:${pagePort}/`], { stdio: 'ignore' }));

// 6. The Tap must list stn1 writing wbs-webrtc-stn1, live, with ≥ 50 frames (1 s of Opus).
const started = Date.now();
while (Date.now() - started < 20000) {
  const session = (await api())?.sessions?.find((candidate) => candidate.kind === 'whip' && candidate.name === 'stn1');
  if (session && session.flow === 'wbs-webrtc-stn1' && session.live && session.packets >= 50) {
    done(0, `PASS the turret page's backup leg: session ${session.id} stn1 → ${session.flow}, ${session.packets} frames in ${((Date.now() - started) / 1000).toFixed(1)} s, buffer ${session.buffer_ms} ms, dBFS ${JSON.stringify(session.dbfs)}`);
    break;
  }
  await sleep(200);
}
if (Date.now() - started >= 20000) done(1, `FAIL no live stn1 session in 20 s: ${JSON.stringify(await api())}`);
