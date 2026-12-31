#!/usr/bin/env node
/*! Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca). */
/**
 * The video contributor end to end: a headless Chrome sends picture and sound to a dry-run Tap
 * (`POST /api/webrtc/video/whip/guest1`), MediaMTX and mxl-srt-gateway carry them into MXL (Media eXchange Layer)
 * flows, the sound comes back through the matrix, and the Tap releases the channel when the browser goes
 * (XTM.WBSps.ca#276).
 *
 * Needs MediaMTX and mxl-srt-gateway already running, the gateway's output domain inside `--domain-base`, a folder
 * under /dev/shm that is not the live Tap's.
 *
 * Usage:
 *   node test/video-contributor-chrome.mjs --tap-bin <Tap>/target/debug/ward-beck-audio-tap --domain-base /dev/shm/x
 *     --mediamtx http://127.0.0.1:8889 --mediamtx-srt mediamtx:8890 --gateway http://127.0.0.1:8120
 */
import { spawn } from 'node:child_process';
import { mkdtempSync, rmSync, existsSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { join, resolve, dirname } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const argument = (name, fallback) => { const at = process.argv.indexOf(name); return at > 0 ? process.argv[at + 1] : fallback; };
const here = dirname(fileURLToPath(import.meta.url));
const tapBinary = resolve(argument('--tap-bin', join(here, '../../../target/release/ward-beck-audio-tap')));
const chrome = argument('--chrome', '/usr/bin/google-chrome');
const programs = { mediamtx: argument('--mediamtx'), mediamtx_srt: argument('--mediamtx-srt'), gateway: argument('--gateway') };
const domainBase = argument('--domain-base');
if (!domainBase || !programs.mediamtx || !programs.gateway) { console.log('give --domain-base, --mediamtx, --mediamtx-srt and --gateway'); process.exit(2); }
const temporary = mkdtempSync(join(process.env.TMPDIR || tmpdir(), 'wbs-webrtc-return-'));
const freePort = () => new Promise((give) => { const server = createServer().listen(0, '127.0.0.1', () => { const { port } = server.address(); server.close(() => give(port)); }); });
const sleep = (milliseconds) => new Promise((give) => setTimeout(give, milliseconds));
const children = [];
const done = (code, message) => {
  console.log(message);
  // SIGKILL: the dry-run Tap can outlive a SIGTERM, and it has nothing to save.
  children.forEach((child) => { try { child.kill('SIGKILL'); } catch {} });
  // Chrome writes its profile for a moment after the signal.
  setTimeout(() => { rmSync(temporary, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 }); process.exit(code); }, 1000);
};

const pagePort = await freePort(), tapPort = await freePort();
const tapAddress = `http://127.0.0.1:${tapPort}`;

/** The page: one video contributor, its sound through the matrix back to the page, then CLOSE. */
async function page(tap, programs) {
  const sleep = (milliseconds) => new Promise((give) => setTimeout(give, milliseconds));
  const context = new AudioContext({ sampleRate: 48000 });
  await context.resume();
  const post = async (path, body) => {
    const reply = await fetch(`${tap}${path}`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) });
    if (!reply.ok) throw new Error(`${path} ${JSON.stringify(body)}: ${reply.status} ${await reply.text()}`);
    return reply.json();
  };
  const exchange = async (connection, path) => {
    await connection.setLocalDescription(await connection.createOffer());
    await new Promise((give) => { connection.onicegatheringstatechange = () => connection.iceGatheringState === 'complete' && give(); setTimeout(give, 2000); });
    const reply = await fetch(`${tap}${path}`, { method: 'POST', headers: { 'Content-Type': 'application/sdp' }, body: connection.localDescription.sdp });
    if (reply.status !== 201) throw new Error(`${path}: ${reply.status} ${await reply.text()}`);
    await connection.setRemoteDescription({ type: 'answer', sdp: await reply.text() });
  };
  await post('/api/webrtc', { video: programs });
  const canvas = document.createElement('canvas');
  canvas.width = 1280; canvas.height = 720;
  document.body.append(canvas);
  const drawing = canvas.getContext('2d');
  let number = 0;
  setInterval(() => { drawing.fillStyle = number++ % 30 < 3 ? '#fff' : '#000'; drawing.fillRect(0, 0, 1280, 720); }, 1000 / 30);
  const tone = context.createOscillator(), level = context.createGain(), destination = context.createMediaStreamDestination();
  tone.frequency.value = 1000; level.gain.value = 0.25;
  tone.connect(level).connect(destination);
  tone.start();
  const connection = new RTCPeerConnection();
  connection.addTransceiver(destination.stream.getAudioTracks()[0], { direction: 'sendonly' });
  const video = connection.addTransceiver(canvas.captureStream(30).getVideoTracks()[0], { direction: 'sendonly' });
  video.setCodecPreferences(RTCRtpSender.getCapabilities('video').codecs.filter((codec) => codec.mimeType === 'video/H264'));
  await exchange(connection, '/api/webrtc/video/whip/guest1');
  const session = async () => (await (await fetch(`${tap}/api/webrtc`)).json()).sessions.find((one) => one.kind === 'video');
  const until = async (what, done) => {
    for (let look = 0; look < 100; look++) { const value = await done(); if (value) return value; await sleep(300); }
    throw new Error(`no ${what}: ${JSON.stringify(await session())}`);
  };
  const live = await until('live picture', async () => { const one = await session(); return one?.live && one.flow && one.video_flow ? one : null; });
  await post('/api/matrix', { in: 1, flow: live.flow });
  await post('/api/matrix', { xp: [1, 1], on: true });
  const back = new RTCPeerConnection();
  const analyser = context.createAnalyser();
  analyser.fftSize = 8192;
  back.ontrack = (event) => {
    const stream = new MediaStream([event.track]);
    const element = new Audio();
    element.muted = true; element.srcObject = stream; void element.play();
    context.createMediaStreamSource(stream).connect(analyser);
  };
  back.addTransceiver('audio', { direction: 'recvonly' });
  await exchange(back, '/api/webrtc/whep/wbs-matrix-out1');
  const heard = await until('tone in the return', async () => {
    const spectrum = new Float32Array(analyser.frequencyBinCount);
    analyser.getFloatFrequencyData(spectrum);
    const bin = Math.round((1000 * analyser.fftSize) / context.sampleRate);
    const decibels = Math.max(-200, ...spectrum.slice(bin - 2, bin + 3));
    return decibels > -40 ? decibels : null;
  });
  // the browser goes without CLOSE: the Tap releases the channel by itself
  connection.close();
  const went = performance.now();
  await until('release', async () => !(await session()));
  return { heard, released_after_seconds: (performance.now() - went) / 1000, video_flow: live.video_flow };
}

let report;
const reported = new Promise((give) => { report = give; });
const html = `<!doctype html><script>(${page})('${tapAddress}', ${JSON.stringify(programs)}).then((outcome) => ({ outcome }), (error) => ({ error: String(error) }))
  .then((result) => fetch('/report', { method: 'POST', body: JSON.stringify(result) }));</script>`;
createServer((request, response) => {
  let body = '';
  request.on('data', (part) => { body += part; });
  request.on('end', () => {
    if (request.url === '/report') { report(JSON.parse(body)); response.end(); return; }
    response.writeHead(200, { 'Content-Type': 'text/html' });
    response.end(html);
  });
}).listen(pagePort, '127.0.0.1');

// The dry-run Tap, alone, every control port on a free port of its own, so that a live Tap keeps its own.
const helper = [join(dirname(tapBinary), '../../host/tests/test-tap-ports.mjs'), join(here, '../../../host/tests/test-tap-ports.mjs')].find(existsSync);
if (!helper) done(2, 'no Ward-Beck-Audio-Tap host/tests/test-tap-ports.mjs beside the Tap binary (--tap-bin)');
const { tapPortEnvironment } = await import(pathToFileURL(helper).href);
children.push(spawn(tapBinary, ['--no-browser'], {
  env: { ...process.env, ...(await tapPortEnvironment()), WBS_DRY_RUN: '1', WBS_PORT: String(tapPort), WBS_PANEL_PORTS: '0', WBS_NO_BROWSER: '1', WBS_IDLE_SECS: '0',
    WBS_SHM_BASE: domainBase, WBS_LOG_FILE: join(temporary, 'tap.log'), WBS_ALLOW_ORIGINS: `http://127.0.0.1:${pagePort}`, WBS_PROCESSES: 'one', WBS_MXL_IP: '127.0.0.1' },
  stdio: 'ignore',
}));
const answers = async () => { try { return (await fetch(`${tapAddress}/api/webrtc`)).ok; } catch { return false; } };
for (let attempt = 0; attempt < 300 && !(await answers()); attempt++) await sleep(100);
if (!(await answers())) done(1, 'FAIL the dry-run Tap did not answer /api/webrtc');

children.push(spawn(chrome, ['--headless=new', `--user-data-dir=${join(temporary, 'profile')}`, '--no-first-run', '--no-default-browser-check',
  '--autoplay-policy=no-user-gesture-required', `http://127.0.0.1:${pagePort}/`], { stdio: 'ignore' }));

const result = await Promise.race([reported, sleep(120000).then(() => ({ error: 'no report from the page in 120 seconds' }))]);
if (result.error) done(1, `FAIL ${result.error}`);
else done(0, `PASS tone in the return ${result.outcome.heard.toFixed(1)} decibels, released ${result.outcome.released_after_seconds.toFixed(1)} seconds after the browser went, video flow ${result.outcome.video_flow}`);
