/*! Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca). */
/**
 * The state of the WEB RTC rack in the XTM: a copy of GET /api/webrtc, the COMS A/B legs, and the POSTs that change
 * them.
 *
 * Why a separate file: the face (index.ts) draws the rack, and this file talks to the Tap. The Tap runs the WebRTC
 * sessions (this repo's rust/): WHIP peers into `wbs-webrtc-<peer>` flows, WHEP players out of any flow.
 */

import { ShownTimer } from '../../src/modules/visible-loop';
import { tapBase } from '../../src/core/tap-base';

/** The Tap's address. Why: the Tap serves /api/webrtc on this machine. */
const DAEMON = tapBase();

/** One session, as GET /api/webrtc gives it in `.sessions`. Why: the face draws one module from it. */
export interface RtcSession {
  id: number;
  /** whip: a peer sends to the Tap; whep: the Tap sends a flow to a peer. */
  kind: 'whip' | 'whep';
  /** WHIP: the peer name (stn1); WHEP: the flow that it sends. */
  name: string;
  /** WHIP: the flow it writes (wbs-webrtc-<peer>); WHEP: the flow it reads. */
  flow: string;
  up_s: number; connected: boolean;
  /** Audio in the last 100 ms. */
  live: boolean;
  age_s: number; packets: number; rtt_ms: number | null; loss: number | null;
  buffer_ms: number; slips: number; concealed: number; dbfs: number[]; error: string;
}
/** The whole reply of GET /api/webrtc. Why: the face reads all its values from this one object. */
export interface WebRtc { host: string; turn: string; max: number; sessions: RtcSession[] }
/** The leg that a COMS endpoint hears: A (PCM), B (this WebRTC backup), DEAD (both stale). */
export type Leg = 'A' | 'B' | 'DEAD';

/** Gives an empty rack. Why: the face draws it before the first reply, and when the Tap does not answer. */
export const fresh = (): WebRtc => ({ host: '', turn: '', max: 32, sessions: [] });

/** A COMS endpoint name: line1 … 8, pnl1 … 8, stn1 … 8. Why: only these peers have an A/B select in the COMS. */
export const isComsSlot = (peer: string): boolean => /^(line|pnl|stn)[1-8]$/.test(peer);

/**
 * Polls GET /api/webrtc each 100 ms while the rack shows (and GET /api/coms each 500 ms when a COMS peer is in),
 * and sends changes with POST /api/webrtc.
 *
 * Why: the face shows the sessions, their levels, and which leg each COMS endpoint hears. The polls stop when the
 * rack is hidden, so that hidden views do not load the Tap ("lazy off screen").
 */
class WebRtcState {
  a: WebRtc = fresh();
  /** The COMS select of each endpoint with a backup leg (GET /api/coms → `ab`). */
  ab: Record<string, Leg> = {};
  online = false;
  private listeners = new Set<() => void>();
  private meters = new Set<() => void>();
  private shape = '';
  private timer = new ShownTimer(100, () => void this.poll());
  private busy = false;
  private comsAt = 0;

  /** Adds a listener for a change other than the levels. Why: the face draws the rack again only then. */
  onChange(cb: () => void): () => void { this.listeners.add(cb); return () => this.listeners.delete(cb); }
  /** Adds a listener that runs after each poll. Why: the meters move with each poll. */
  onLevels(cb: () => void): () => void { this.meters.add(cb); return () => this.meters.delete(cb); }
  /** Calls each change listener. Why: one place tells the face to draw the rack again. */
  private emit(): void { this.listeners.forEach((cb) => cb()); }
  /** Polls only while `el` shows on the screen. Why: hidden views must not load the Tap. */
  watch(el: Element): void { this.timer.watch(el); }

  /**
   * Gets GET /api/webrtc once, and GET /api/coms each 500 ms when a session is a COMS endpoint.
   *
   * Why: the timer calls this each 100 ms. `busy` stops a second poll while one is open.
   */
  async poll(): Promise<void> {
    if (this.busy) return;
    this.busy = true;
    try {
      this.a = await (await fetch(`${DAEMON}/api/webrtc`, { cache: 'no-store' })).json();
      this.online = true;
      if (this.a.sessions.some((s) => s.kind === 'whip' && isComsSlot(s.name)) && Date.now() - this.comsAt >= 500) {
        this.comsAt = Date.now();
        this.ab = (await (await fetch(`${DAEMON}/api/coms`, { cache: 'no-store' })).json())?.ab ?? {};
      }
    } catch {
      if (this.online) { this.online = false; this.a = fresh(); this.ab = {}; this.shape = ''; this.emit(); }
      return;
    } finally { this.busy = false; }
    // The shape is the reply without the values that move all the time. The face draws the rack again only when
    // the shape changes.
    const moving = new Set(['dbfs', 'age_s', 'buffer_ms', 'packets', 'up_s', 'rtt_ms', 'loss', 'concealed']);
    const shape = JSON.stringify([this.a, this.ab], (k, v) => (moving.has(k) ? undefined : v));
    if (shape !== this.shape) { this.shape = shape; this.emit(); }
    this.meters.forEach((cb) => cb());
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

/** The one WEB RTC state of the XTM. Why: all faces of the rack share one poll. */
export const webrtc = new WebRtcState();
