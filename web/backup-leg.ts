/*! Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca). */
/**
 * The backup leg of a panel page: an M7886 turret page (:789n) or an M7880 line page (:788n) sends its microphone
 * to the Tap with WHIP, as the WebRTC (Opus) hot standby of its PCM.
 *
 * Why: XTM.WBSps.ca#91 build step 5, "turret pages open their backup leg automatically" (the report's
 * recommendation, taken 2026-12-13). The Tap writes it to `wbs-webrtc-<slot>` (stn<n> for a turret, line<n> for a line
 * panel); the COMS A/B select hears it only when the PCM's write head is more than 20 ms old.
 *
 * - One stereo Opus track, 128 kb/s, in-band FEC: the answer's fmtp gets `stereo=1;maxaveragebitrate=128000` so the
 *   browser sends that (the Tap's decoder takes mono or stereo).
 * - No browser processing (echo cancel, noise suppression, gain): the COMS chain (GATE › EQ › COMP) does that, on
 *   both legs alike.
 * - TURN: from GET /api/webrtc `turn` (empty = LAN only).
 * - A page with no microphone access (an insecure http:// origin other than localhost, or a refused permission)
 *   sends nothing and says so once in the console; the PCM leg is not touched.
 * - A failed or closed connection tries again after 5 s, for as long as the page is open.
 */

import { tapBase } from '../../src/core/tap-base';

/** Gives the COMS slot of a panel id: M7886.3 → stn3, M494.3 (the M7880) → line3, other → ''. */
export const slotOfPanel = (panel: string): string => {
  const m = /^(M7886|M494|M7880)\.([1-8])$/i.exec(panel);
  if (!m) return '';
  return (m[1]!.toUpperCase() === 'M7886' ? 'stn' : 'line') + m[2];
};

/**
 * Gives the answer SDP with stereo 128 kb/s Opus asked of the sender. Why: the answer's fmtp is what the browser
 * sends by; without `stereo=1` it sends mono.
 */
export const stereoAnswer = (sdp: string): string => {
  const pt = /a=rtpmap:(\d+) opus\/48000/i.exec(sdp)?.[1];
  if (!pt) return sdp;
  const want: Record<string, string> = { stereo: '1', 'sprop-stereo': '1', maxaveragebitrate: '128000', useinbandfec: '1' };
  const line = new RegExp(`^a=fmtp:${pt} (.*)$`, 'm');
  const have = line.exec(sdp);
  if (!have) return sdp.replace(new RegExp(`(a=rtpmap:${pt} [^\\r\\n]*\\r?\\n)`), `$1a=fmtp:${pt} ${Object.entries(want).map(([k, v]) => `${k}=${v}`).join(';')}\r\n`);
  const kv = new Map(have[1]!.trim().split(';').filter(Boolean).map((p) => p.split('=') as [string, string]));
  for (const [k, v] of Object.entries(want)) kv.set(k, v);
  return sdp.replace(line, `a=fmtp:${pt} ${[...kv].map(([k, v]) => `${k}=${v}`).join(';')}`);
};

/** The time between tries, ms. Why: a Tap that restarts or a lost LAN comes back without a page reload. */
const RETRY_MS = 5000;

/**
 * Opens the backup leg of `panel` and keeps it open. Gives a stop function. `base` is the Tap (default: this page's).
 *
 * Why: the panel page calls it once at start (src/app.ts); the operator does nothing. The test
 * (test/backup-leg-chrome.mjs) gives the base of a dry-run Tap.
 */
export function openBackupLeg(panel: string, base: string = tapBase()): () => void {
  const slot = slotOfPanel(panel);
  if (!slot) return () => {};
  if (!navigator.mediaDevices?.getUserMedia || typeof RTCPeerConnection === 'undefined') {
    console.info(`WEB RTC: ${panel} sends no backup leg (no microphone access on this origin)`);
    return () => {};
  }
  let stopped = false;
  let pc: RTCPeerConnection | null = null;
  let mic: MediaStream | null = null;
  let timer = 0;
  const again = () => { if (!stopped && !timer) timer = window.setTimeout(() => { timer = 0; void connect(); }, RETRY_MS); };
  const connect = async (): Promise<void> => {
    pc?.close();
    pc = null;
    try {
      mic ??= await navigator.mediaDevices.getUserMedia({
        audio: { channelCount: 2, echoCancellation: false, noiseSuppression: false, autoGainControl: false },
      });
      const turn = String((await (await fetch(`${base}/api/webrtc`, { cache: 'no-store' })).json())?.turn ?? '');
      const p = new RTCPeerConnection({ iceServers: turn ? [{ urls: turn }] : [] });
      pc = p;
      p.addTransceiver(mic.getAudioTracks()[0]!, { direction: 'sendonly' });
      p.onconnectionstatechange = () => { if (p === pc && (p.connectionState === 'failed' || p.connectionState === 'closed')) again(); };
      await p.setLocalDescription(await p.createOffer());
      const r = await fetch(`${base}/api/webrtc/whip/${slot}`, { method: 'POST', headers: { 'Content-Type': 'application/sdp' }, body: p.localDescription!.sdp });
      if (r.status !== 201) throw new Error(`WHIP ${r.status}`);
      await p.setRemoteDescription({ type: 'answer', sdp: stereoAnswer(await r.text()) });
    } catch (e) {
      // a refused microphone stops here for good; a Tap that does not answer is tried again
      if (e instanceof DOMException && (e.name === 'NotAllowedError' || e.name === 'NotFoundError')) {
        console.info(`WEB RTC: ${panel} sends no backup leg (${e.name})`);
        return;
      }
      again();
    }
  };
  void connect();
  return () => { stopped = true; clearTimeout(timer); pc?.close(); mic?.getTracks().forEach((t) => t.stop()); };
}
