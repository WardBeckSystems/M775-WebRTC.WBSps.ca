/*! Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca). */
/**
 * The backup leg of a panel page: an M7886 turret page (:789n) or an M7880 line page (:788n) sends its microphone
 * to the Tap with WHIP, as the WebRTC (Opus) hot standby of its PCM (Pulse-Code Modulation).
 *
 * Why: XTM.WBSps.ca#91 build step 5, "turret pages open their backup leg automatically" (the report's
 * recommendation, taken 2026-12-13). The Tap writes it to `wbs-webrtc-<slot>` (`stn<n>` for a turret, `line<n>` for a line
 * panel); the COMS A/B select hears it only when the PCM's write head is more than 20 milliseconds old.
 *
 * - One stereo Opus track, 128 kb/s, in-band FEC (Forward Error Correction): the answer's fmtp gets `stereo=1;maxaveragebitrate=128000` so the
 *   browser sends that (the Tap's decoder takes mono or stereo).
 * - No browser processing (echo cancel, noise suppression, gain): the COMS chain (`GATE › EQ › COMP`) does that, on
 *   both legs alike.
 * - TURN: from GET /api/webrtc `turn` (empty = LAN (Local Area Network) only).
 * - A page with no microphone access (an insecure http:// origin other than localhost, or a refused permission)
 *   sends nothing and says so once in the console; the PCM leg is not touched.
 * - A failed or closed connection tries again after 5 seconds, for as long as the page is open.
 */

import { tapBase } from '../../src/core/tap-base';

/** Gives the COMS slot of a panel id: M7886.3 → `stn3`, M494.3 (the M7880) → line3, other → ''. */
export const slotOfPanel = (panel: string): string => {
  const panelMatch = /^(M7886|M494|M7880)\.([1-8])$/i.exec(panel);
  if (!panelMatch) return '';
  return (panelMatch[1]!.toUpperCase() === 'M7886' ? 'stn' : 'line') + panelMatch[2];
};

/**
 * Gives the answer SDP (Session Description Protocol) with stereo 128 kb/s Opus asked of the sender. Why: the answer's fmtp is what the browser
 * sends by; without `stereo=1` it sends mono.
 */
export const stereoAnswer = (sdp: string): string => {
  const payloadType = /a=rtpmap:(\d+) opus\/48000/i.exec(sdp)?.[1];
  if (!payloadType) return sdp;
  const want: Record<string, string> = { stereo: '1', 'sprop-stereo': '1', maxaveragebitrate: '128000', useinbandfec: '1' };
  const line = new RegExp(`^a=fmtp:${payloadType} (.*)$`, 'm');
  const have = line.exec(sdp);
  if (!have) return sdp.replace(new RegExp(`(a=rtpmap:${payloadType} [^\\r\\n]*\\r?\\n)`), `$1a=fmtp:${payloadType} ${Object.entries(want).map(([key, value]) => `${key}=${value}`).join(';')}\r\n`);
  const parameters = new Map(have[1]!.trim().split(';').filter(Boolean).map((pair) => pair.split('=') as [string, string]));
  for (const [key, value] of Object.entries(want)) parameters.set(key, value);
  return sdp.replace(line, `a=fmtp:${payloadType} ${[...parameters].map(([key, value]) => `${key}=${value}`).join(';')}`);
};

/** The time between tries, in milliseconds. Why: a Tap that restarts or a lost network comes back without a page reload. */
const RETRY_MILLISECONDS = 5000;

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
  let peerConnection: RTCPeerConnection | null = null;
  let microphone: MediaStream | null = null;
  let timer = 0;
  const again = () => { if (!stopped && !timer) timer = window.setTimeout(() => { timer = 0; void connect(); }, RETRY_MILLISECONDS); };
  const connect = async (): Promise<void> => {
    peerConnection?.close();
    peerConnection = null;
    try {
      microphone ??= await navigator.mediaDevices.getUserMedia({
        audio: { channelCount: 2, echoCancellation: false, noiseSuppression: false, autoGainControl: false },
      });
      const turn = String((await (await fetch(`${base}/api/webrtc`, { cache: 'no-store' })).json())?.turn ?? '');
      const connection = new RTCPeerConnection({ iceServers: turn ? [{ urls: turn }] : [] });
      peerConnection = connection;
      connection.addTransceiver(microphone.getAudioTracks()[0]!, { direction: 'sendonly' });
      connection.onconnectionstatechange = () => { if (connection === peerConnection && (connection.connectionState === 'failed' || connection.connectionState === 'closed')) again(); };
      await connection.setLocalDescription(await connection.createOffer());
      const reply = await fetch(`${base}/api/webrtc/whip/${slot}`, { method: 'POST', headers: { 'Content-Type': 'application/sdp' }, body: connection.localDescription!.sdp });
      if (reply.status !== 201) throw new Error(`WHIP ${reply.status}`);
      await connection.setRemoteDescription({ type: 'answer', sdp: stereoAnswer(await reply.text()) });
    } catch (connectError) {
      // a refused microphone stops here for good; a Tap that does not answer is tried again
      if (connectError instanceof DOMException && (connectError.name === 'NotAllowedError' || connectError.name === 'NotFoundError')) {
        console.info(`WEB RTC: ${panel} sends no backup leg (${connectError.name})`);
        return;
      }
      again();
    }
  };
  void connect();
  return () => { stopped = true; clearTimeout(timer); peerConnection?.close(); microphone?.getTracks().forEach((track) => track.stop()); };
}
