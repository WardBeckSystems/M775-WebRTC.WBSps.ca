/*! Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca). */
/**
 * The state of the `WEB RTC` rack in the XTM (Ward-Beck XTM console): a copy of GET /api/webrtc, the COMS A/B legs, and the POSTs that change
 * them.
 *
 * Why a separate file: the face (index.ts) draws the rack, and this file talks to the Tap. The Tap runs the WebRTC
 * sessions (this repository's rust/): WHIP peers into `wbs-webrtc-<peer>` flows, WHEP (WebRTC-HTTP Egress Protocol) players out of any flow.
 */

import { ShownTimer } from '../../src/modules/visible-loop';
import { tapBase } from '../../src/core/tap-base';

/** The Tap's address. Why: the Tap serves /api/webrtc on this machine. */
const DAEMON = tapBase();

/** One session, as GET /api/webrtc gives it in `.sessions`. Why: the face draws one module from it. */
export interface RtcSession {
  id: number;
  /** whip: a peer sends to the Tap; whep: the Tap sends a flow to a peer; video: a browser's picture and sound. */
  kind: 'whip' | 'whep' | 'video';
  /** WHIP: the peer name (stn1); WHEP: the flow that it sends. */
  name: string;
  /** WHIP: the flow it writes (wbs-webrtc-<peer>); WHEP: the flow it reads. */
  flow: string;
  /** Video only: the picture's flow. */
  video_flow?: string;
  up_s: number; connected: boolean;
  /** Audio in the last 100 milliseconds. */
  live: boolean;
  age_s: number; packets: number; rtt_ms: number | null; loss: number | null;
  buffer_ms: number; slips: number; concealed: number; dbfs: number[]; error: string;
}
/** The whole reply of GET /api/webrtc. Why: the face reads all its values from this one object. */
export interface WebRtc { host: string; turn: string; max: number; sessions: RtcSession[]; video?: { ready: boolean } }
/** The leg that a COMS endpoint hears: A (PCM (Pulse-Code Modulation)), B (this WebRTC backup), DEAD (both stale). */
export type Leg = 'A' | 'B' | 'DEAD';

/** Gives an empty rack. Why: the face draws it before the first reply, and when the Tap does not answer. */
export const fresh = (): WebRtc => ({ host: '', turn: '', max: 32, sessions: [] });

/**
 * Gives the name of a flow for a small screen: its label with no brand at the start and no format in brackets. A flow
 * with no label gives its id in words (wbs-flow-master-stereo: "master stereo").
 *
 * Why: the INPUT of the M775T showed a cut id (FLOW-MAS). The tooltip keeps the full label and the id.
 */
export const flowName = (id: string, label?: string): string =>
  (label ?? '').replace(/\s*\([^)]*\)\s*$/, '').replace(/^(Ward-Beck|WBS)\s+/i, '').replace(/\s+flow$/i, '').trim()
  || id.replace(/^wbs-(flow-)?/, '').replace(/-/g, ' ');

/** A COMS endpoint name: line1 … 8, pnl1 … 8, stn1 … 8. Why: only these peers have an A/B select in the COMS. */
export const isComsSlot = (peer: string): boolean => /^(line|pnl|stn)[1-8]$/.test(peer);

/**
 * Polls GET /api/webrtc each 100 milliseconds while the rack shows (and GET /api/coms each 500 milliseconds when a COMS peer is in, and
 * GET /api/racks/flows each 5 s when a player is connected: the names of the flows),
 * and sends changes with POST /api/webrtc.
 *
 * Why: the face shows the sessions, their levels, and which leg each COMS endpoint hears. The polls stop when the
 * rack is hidden, so that hidden views do not load the Tap ("lazy off screen").
 */
class WebRtcState {
  reply: WebRtc = fresh();
  /** The COMS select of each endpoint with a backup leg (GET /api/coms → `ab`). */
  ab: Record<string, Leg> = {};
  online = false;
  private listeners = new Set<() => void>();
  private meters = new Set<() => void>();
  private shape = '';
  private timer = new ShownTimer(100, () => void this.poll());
  private busy = false;
  private comsAt = 0;
  /** The labels of the Tap's flows, by id (GET /api/racks/flows). Read only while a player is connected. */
  names: Record<string, string> = {};
  private namesAt = 0;

  /** Adds a listener for a change other than the levels. Why: the face draws the rack again only then. */
  onChange(listener: () => void): () => void { this.listeners.add(listener); return () => this.listeners.delete(listener); }
  /** Adds a listener that runs after each poll. Why: the meters move with each poll. */
  onLevels(listener: () => void): () => void { this.meters.add(listener); return () => this.meters.delete(listener); }
  /** Calls each change listener. Why: one place tells the face to draw the rack again. */
  private emit(): void { this.listeners.forEach((listener) => listener()); }
  /** Polls only while `el` shows on the screen. Why: hidden views must not load the Tap. */
  watch(element: Element): void { this.timer.watch(element); }

  /**
   * Gets GET /api/webrtc once, and GET /api/coms each 500 milliseconds when a session is a COMS endpoint.
   *
   * Why: the timer calls this each 100 milliseconds. `busy` stops a second poll while one is open.
   */
  async poll(): Promise<void> {
    if (this.busy) return;
    this.busy = true;
    try {
      this.reply = await (await fetch(`${DAEMON}/api/webrtc`, { cache: 'no-store' })).json();
      this.online = true;
      if (this.reply.sessions.some((session) => session.kind === 'whip' && isComsSlot(session.name)) && Date.now() - this.comsAt >= 500) {
        this.comsAt = Date.now();
        this.ab = (await (await fetch(`${DAEMON}/api/coms`, { cache: 'no-store' })).json())?.ab ?? {};
      }
      if (this.reply.sessions.some((session) => session.kind === 'whep') && Date.now() - this.namesAt >= 5000) {
        this.namesAt = Date.now();
        const flows: { id: string; label: string }[] = (await (await fetch(`${DAEMON}/api/racks/flows`, { cache: 'no-store' })).json())?.flows ?? [];
        this.names = Object.fromEntries(flows.map((flow) => [flow.id, flow.label]));
      }
    } catch {
      if (this.online) { this.online = false; this.reply = fresh(); this.ab = {}; this.shape = ''; this.emit(); }
      return;
    } finally { this.busy = false; }
    // The shape is the reply without the values that move all the time. The face draws the rack again only when
    // the shape changes.
    const moving = new Set(['dbfs', 'age_s', 'buffer_ms', 'packets', 'up_s', 'rtt_ms', 'loss', 'concealed']);
    const shape = JSON.stringify([this.reply, this.ab, this.reply.sessions.map((session) => this.names[session.flow])], (key, value) => (moving.has(key) ? undefined : value));
    if (shape !== this.shape) { this.shape = shape; this.emit(); }
    this.meters.forEach((listener) => listener());
  }

  /**
   * Ends session `id` with POST /api/webrtc {"close": id}.
   *
   * Why: the Tap host has no DELETE, so WHIP's DELETE is this POST. The peer's page connects again if it wants.
   */
  close(id: number): void {
    if (!this.online) return;
    void fetch(`${DAEMON}/api/webrtc`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ close: id }) })
      .catch(() => {})
      .finally(() => { this.shape = ''; void this.poll(); });
  }
}

/** The one `WEB RTC` state of the XTM. Why: all faces of the rack share one poll. */
export const webrtc = new WebRtcState();
