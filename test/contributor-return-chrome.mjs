#!/usr/bin/env node
/*! Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca). */
/**
 * The mix-minus return of browser contributors, end to end: a real headless Chrome sends two contributors with WHIP
 * (WebRTC-HTTP Ingestion Protocol) into a dry-run Tap, the M826 matrix mixer makes one return for each, and each
 * contributor takes its return back with WHEP (WebRTC-HTTP Egress Protocol).
 *
 * Why: WardBeckSystems/XTM.WBSps.ca#276 asks for a mix-minus return for each contributor. This test runs the recipe of
 * README.md ("A contributor's mix-minus return") and listens to what each browser receives: the other contributor's
 * tone, and not its own.
 *
 * Contributor `guest1` sends a 500 hertz tone and `guest2` a 3000 hertz tone.
 *
 * It starts its own dry-run Tap (WBS_DRY_RUN=1) on a spare port with its own ring folder and log, never :8467, and a
 * headless Chrome with a fresh profile and no fixed debug port.
 *
 * Usage:
 *   node test/contributor-return-chrome.mjs --tap-bin <Tap repository>/target/release/ward-beck-audio-tap
 * Then `guest2` connects again, and the return of `guest1` is measured once more.
 * Passes when each return holds the other tone at least 30 decibels above its own tone.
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

/** The page: two contributors, their patch in the matrix, their returns, and what each return sounds like. */
async function page(tap) {
  const sleep = (milliseconds) => new Promise((give) => setTimeout(give, milliseconds));
  const context = new AudioContext({ sampleRate: 48000 });
  await context.resume();
  const exchange = async (connection, path) => {
    await connection.setLocalDescription(await connection.createOffer());
    const reply = await fetch(`${tap}${path}`, { method: 'POST', headers: { 'Content-Type': 'application/sdp' }, body: connection.localDescription.sdp });
    if (reply.status !== 201) throw new Error(`${path}: ${reply.status} ${await reply.text()}`);
    await connection.setRemoteDescription({ type: 'answer', sdp: await reply.text() });
  };
  const matrix = async (body) => {
    const reply = await fetch(`${tap}/api/matrix`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) });
    if (!reply.ok) throw new Error(`/api/matrix ${JSON.stringify(body)}: ${reply.status} ${await reply.text()}`);
  };
  const contribute = async (peer, hertz) => {
    const tone = context.createOscillator();
    const level = context.createGain();
    const destination = context.createMediaStreamDestination();
    tone.frequency.value = hertz;
    level.gain.value = 0.25;
    tone.connect(level).connect(destination);
    tone.start();
    const connection = new RTCPeerConnection();
    connection.addTransceiver(destination.stream.getAudioTracks()[0], { direction: 'sendonly' });
    await exchange(connection, `/api/webrtc/whip/${peer}`);
    return connection;
  };
  await contribute('guest1', 500);
  const second = await contribute('guest2', 3000);
  await sleep(1000);
  // Contributor n is input n; its return is output n, which takes every contributor but n.
  await matrix({ in: 1, flow: 'wbs-webrtc-guest1' });
  await matrix({ in: 2, flow: 'wbs-webrtc-guest2' });
  await matrix({ xp: [2, 1], on: true });
  await matrix({ xp: [1, 2], on: true });
  await sleep(1000);
  const listen = async (output) => {
    const connection = new RTCPeerConnection();
    const analyser = context.createAnalyser();
    analyser.fftSize = 8192;
    analyser.smoothingTimeConstant = 0;
    connection.ontrack = (event) => {
      const stream = new MediaStream([event.track]);
      // Chrome gives a remote track to Web Audio only while a media element also plays it.
      const element = new Audio();
      element.muted = true;
      element.srcObject = stream;
      void element.play();
      context.createMediaStreamSource(stream).connect(analyser);
    };
    connection.addTransceiver('audio', { direction: 'recvonly' });
    await exchange(connection, `/api/webrtc/whep/wbs-matrix-out${output}`);
    return analyser;
  };
  const returns = [await listen(1), await listen(2)];
  const levelAt = (analyser, hertz) => {
    const spectrum = new Float32Array(analyser.frequencyBinCount);
    analyser.getFloatFrequencyData(spectrum);
    const bin = Math.round((hertz * analyser.fftSize) / context.sampleRate);
    return Math.max(-200, ...spectrum.slice(bin - 2, bin + 3));
  };
  // Looks at a return each 200 milliseconds until ten windows had sound (at most 20 seconds), and gives the window in
  // the middle, ordered by how far the two tones are apart. Why: on a busy computer a single window can fall in a gap.
  const measure = async (analyser) => {
    const windows = [];
    for (let look = 0; look < 100 && windows.length < 10; look++) {
      await sleep(200);
      const heard = { low: levelAt(analyser, 500), high: levelAt(analyser, 3000) };
      if (Math.max(heard.low, heard.high) > -60) windows.push(heard);
    }
    windows.sort((one, other) => (one.high - one.low) - (other.high - other.low));
    return windows[Math.floor(windows.length / 2)] ?? { low: -200, high: -200 };
  };
  await sleep(2000);
  const before = [await measure(returns[0]), await measure(returns[1])];
  // guest2 connects again: the Tap ends its old session, and the patch must take the new flow with no new POST.
  second.close();
  await contribute('guest2', 3000);
  await sleep(3000);
  return [...before, await measure(returns[0])];
}

let report;
const reported = new Promise((give) => { report = give; });
const html = `<!doctype html><script>(${page})('${tapAddress}').then((returns) => ({ returns }), (error) => ({ error: String(error) }))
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
    WBS_SHM_BASE: join(temporary, 'mxl'), WBS_LOG_FILE: join(temporary, 'tap.log'), WBS_ALLOW_ORIGINS: `http://127.0.0.1:${pagePort}`, WBS_PROCESSES: 'one', WBS_MXL_IP: '127.0.0.1' },
  stdio: 'ignore',
}));
const answers = async () => { try { return (await fetch(`${tapAddress}/api/webrtc`)).ok; } catch { return false; } };
for (let attempt = 0; attempt < 300 && !(await answers()); attempt++) await sleep(100);
if (!(await answers())) done(1, 'FAIL the dry-run Tap did not answer /api/webrtc');

children.push(spawn(chrome, ['--headless=new', `--user-data-dir=${join(temporary, 'profile')}`, '--no-first-run', '--no-default-browser-check',
  '--autoplay-policy=no-user-gesture-required', `http://127.0.0.1:${pagePort}/`], { stdio: 'ignore' }));

const result = await Promise.race([reported, sleep(90000).then(() => ({ error: 'no report from the page in 90 seconds' }))]);
if (result.error) done(1, `FAIL ${result.error}`);
else {
  const [first, second, again] = result.returns;
  const names = ['return 1', 'return 2', 'return 1 after guest2 connected again'];
  const text = result.returns.map((heard, index) => `${names[index]}: 500 Hz ${heard.low.toFixed(1)}, 3000 Hz ${heard.high.toFixed(1)} decibels`).join('; ');
  const holdsHigh = (heard) => heard.high > -60 && heard.high - heard.low >= 30;
  const good = holdsHigh(first) && holdsHigh(again) && second.low > -60 && second.low - second.high >= 30;
  done(good ? 0 : 1, `${good ? 'PASS' : 'FAIL'} ${text}`);
}
