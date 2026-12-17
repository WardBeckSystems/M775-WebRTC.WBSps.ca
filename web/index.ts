/*! Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca). */
/**
 * The face of the WEB RTC rack (MOIP → WEB RTC): one module for each WebRTC session of the Tap.
 *
 * Why: the user asked for it (XTM.WBSps.ca#91, 2026-12-12): raw PCM stays the primary path of the intercom and the
 * turrets; a WebRTC (Opus) leg runs in the background as a hot standby, and a new MOIP tab WEB RTC routes WebRTC
 * audio into the MXL pool. This file draws the modules and sends the user's clicks. webrtc.ts holds the state.
 *
 * WEB RTC IN (a WHIP peer, one module each):
 * - PEER: yellow, the peer's name (stn1 = turret 1, pnl1 = panel 1, line1 = line 1, or any other name).
 * - The lamp: for a COMS endpoint, the leg that the COMS hears: green A (the PCM), amber B (this WebRTC backup),
 *   red DEAD (both stale). For another peer: green while audio comes, red when not.
 * - The micro POD-22 bars: the peer's two channels.
 * - OUT: its MXL flow, wbs-webrtc-<peer>, for the router and the COMS. "<n> SLIP" in red when the buffer slipped.
 * - CLOSE: ends the session (the peer's page connects again if it wants).
 *
 * WEB RTC OUT (a WHEP player, one module each): INPUT, the flow that it sends; the lamp green while it sends; the
 * bars; CLOSE.
 *
 * With no session, one idle module says NO PEER. The model numbers top right: M775 (IN), M775T (OUT).
 */

import { registerApiHover, type ApiTarget } from '../../src/app/api-hover';
import { dotName, twoLines } from '../../src/views/xtm/lib/dot-name';
import { Pod22Rack8 } from '../../src/meters/pod22';
import { webrtc, flowName, isComsSlot, type RtcSession, type Leg } from './webrtc';
import './webrtc.css';

/** Escapes text for HTML. Why: peer names come from the network and go into innerHTML. */
const esc = (v: unknown): string =>
  String(v ?? '').replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]!));
/** The width of each dot-matrix screen, in characters. Why: all screens on the module have the same width. */
const COLS = 7;
/** Gives a name on two rows of a screen, in whole words. Why: a flow's name is longer than one row. */
const two = (text: string, colour: 'green' | 'red'): string =>
  `<span class="rtc-two">${twoLines(text, COLS).map((t) => dotName(t || ' ', COLS, '', colour)).join('')}</span>`;
/** The CLOSE key. With no session it is there, but it does nothing. Why: the face is the same with a peer and without. */
const closeKey = (on: boolean): string =>
  `<div class="wbs-mod-grp rtc-grow"><button type="button" class="wbs-key"${on ? ' data-rtc-close title="End this session"' : ' disabled title="No session to end"'}>CLOSE</button></div>`;
/** The two bar slots of a session's meter. Why: the Opus track is stereo; Pod22Rack8 fills `[data-meter-ch]`. */
const bars = (id: number): string =>
  `<div class="rc-tx-bars rtc-bars" data-rtc-bars="${id}"><span class="rc-tx-pair"><div class="rc-tx-bar" data-meter-ch="0"></div><div class="rc-tx-bar" data-meter-ch="1"></div></span></div>`;
/**
 * The model numbers (XTM.WBSps.ca#91, 2026-12-13): M775 = WEB RTC IN (the intercom's backup receiver), M775T = WEB RTC
 * OUT (its transmit variant). Why: the user's numbering rule (2026-12-13, "make suggestions on WBS styling"): a new
 * function takes a free number in its family's range. M775 is free in the M77x intercom/data family (M772 Data
 * Transmit Receive, M773 / M774 Intercom) of tools/module_names.tsv, and in no face.
 */
const RX_MODEL = 'M775';
const TX_MODEL = 'M775T';
/** The top of a module: WBS, the screw, and the model number. */
const TOP = (model: string): string => `<div class="wbs-mod-top"><span>WBS</span><i class="wbs-screw"></i><span>${model}</span></div>`;

/**
 * Gives the lamp's class and its tip for a WHIP session.
 *
 * Why: a COMS endpoint shows which leg is heard (A green, B amber, DEAD red); another peer shows if audio comes.
 */
function inLamp(s: RtcSession): [string, string] {
  const leg: Leg | undefined = isComsSlot(s.name) ? webrtc.ab[s.name] : undefined;
  if (leg === 'A') return ['lit', `${s.name.toUpperCase()}: the COMS hears leg A (the PCM); this backup is ready`];
  if (leg === 'B') return ['amber', `${s.name.toUpperCase()}: the PCM is stale; the COMS hears this WebRTC backup`];
  if (leg === 'DEAD') return ['bad', `${s.name.toUpperCase()}: both legs are stale; the COMS hears silence`];
  return s.live ? ['lit', 'audio comes'] : ['bad', s.connected ? 'no audio for more than 100 ms' : 'connecting'];
}

/** Gives the RTT and loss of a session as a tip. Why: the face shows them only on the pointer (less is more). */
const netTip = (s: RtcSession): string =>
  `${s.rtt_ms == null ? 'RTT not measured yet' : `RTT ${s.rtt_ms} ms`}, ${s.loss == null ? 'no loss report yet' : `loss ${Math.round(s.loss * 1000) / 10} %`}, ${s.packets} frames, ${s.concealed} samples concealed, buffer ${s.buffer_ms} ms`;

/** Gives the HTML of one WEB RTC IN module (a WHIP peer). Why: the face draws the rack again at each change. */
function inHtml(s: RtcSession): string {
  const [lamp, tip] = inLamp(s);
  const slip = s.slips > 0 ? `<span class="rtc-slips" title="${s.slips} slips: the buffer went empty or too full">${dotName(`${s.slips} SLIP`, COLS, '', 'red')}</span>` : '';
  return `<section class="wbs-mod ir-mod rtc-mod rtc-in" data-rtc="${s.id}" aria-label="WebRTC peer ${esc(s.name)}">
    ${TOP(RX_MODEL)}
    <div class="wbs-mod-grp" data-title="PEER" title="${esc(`${s.name}: ${netTip(s)}`)}">${dotName(s.name.toUpperCase(), COLS, '', 'yellow')}</div>
    <div class="wbs-mod-grp"><i class="rtc-lamp ${lamp}" title="${esc(tip)}"></i></div>
    <div class="wbs-mod-grp rtc-meter">${bars(s.id)}</div>
    <div class="wbs-mod-grp" data-title="OUT" title="${esc(`${s.flow}: the MXL flow it writes, for the router and the COMS`)}">${two(s.flow.replace(/^wbs-webrtc-/, 'RTC ').toUpperCase(), s.live ? 'green' : 'red')}${slip}</div>
    ${closeKey(true)}
    <div class="wbs-mod-does">WEB RTC IN</div>
  </section>`;
}

/** Gives the HTML of one WEB RTC OUT module (a WHEP player). Why: the face draws the rack again at each change. */
function outHtml(s: RtcSession): string {
  return `<section class="wbs-mod ir-mod rtc-mod rtc-out" data-rtc="${s.id}" aria-label="WebRTC player of ${esc(s.flow)}">
    ${TOP(TX_MODEL)}
    <div class="wbs-mod-grp" data-title="INPUT" title="${esc(`${webrtc.names[s.flow] ?? s.flow} (${s.flow}): the flow it sends; ${s.error || netTip(s)}`)}">${two(flowName(s.flow, webrtc.names[s.flow]).toUpperCase(), s.live ? 'green' : 'red')}</div>
    <div class="wbs-mod-grp"><i class="rtc-lamp ${s.live ? 'lit' : 'bad'}" title="${esc(s.live ? 'sending' : s.error || 'not sending')}"></i></div>
    <div class="wbs-mod-grp rtc-meter">${bars(s.id)}</div>
    ${closeKey(true)}
    <div class="wbs-mod-does">WEB RTC OUT</div>
  </section>`;
}

/** Gives the idle module shown when there is no session. Why: the rack is never empty; it says how to connect. */
function idleHtml(): string {
  const tip = webrtc.online ? `A peer connects with WHIP: POST /api/webrtc/whip/<peer> (the SDP offer). A player with WHEP: POST /api/webrtc/whep/<flow>.` : 'The Tap does not answer';
  return `<section class="wbs-mod ir-mod rtc-mod rtc-in ir-idle" aria-label="WebRTC: no peer">
    ${TOP(RX_MODEL)}
    <div class="wbs-mod-grp" data-title="PEER" title="${esc(tip)}">${dotName(webrtc.online ? 'NO PEER' : 'NO TAP', COLS, '', 'red')}</div>
    <div class="wbs-mod-grp"><i class="rtc-lamp"></i></div>
    <div class="wbs-mod-grp rtc-meter">${bars(0)}</div>
    <div class="wbs-mod-grp" data-title="OUT">${two('', 'red')}</div>
    ${closeKey(false)}
    <div class="wbs-mod-does">WEB RTC IN</div>
  </section>`;
}

/**
 * The view of the WEB RTC rack: it draws the modules, moves the meters and handles the clicks.
 *
 * Why: the XTM shows this view under MOIP → WEB RTC.
 */
export class WebRtcView {
  private meters = new Map<number, Pod22Rack8>();

  constructor(private el: HTMLElement) {}

  /** Connects the view to the state, starts the polls while the view shows and draws the rack. Why: the XTM calls it once. */
  build(): this {
    webrtc.onChange(() => this.render());
    webrtc.onLevels(() => this.levels());
    webrtc.watch(this.el);
    this.render();
    this.el.addEventListener('click', (e) => this.click(e));
    registerApiHover((el) => this.apiOf(el));
    return this;
  }

  /** Draws all modules again and makes their meters. Why: a session came, went, or changed its state. */
  private render(): void {
    const s = webrtc.a.sessions;
    const mods = s.length ? [...s.filter((x) => x.kind === 'whip').map(inHtml), ...s.filter((x) => x.kind === 'whep').map(outHtml)].join('') : idleHtml();
    this.el.innerHTML = `<div class="wbs-bay ir-bay rtc-bay">${mods}</div>`;
    this.meters = new Map([...this.el.querySelectorAll<HTMLElement>('[data-rtc-bars]')].map((h) => [+h.dataset.rtcBars!, new Pod22Rack8(h, 2, true)]));
    this.levels();
  }

  /** Moves the meters to the levels of the last poll. Why: a session without audio shows no level. */
  private levels(): void {
    for (const s of webrtc.a.sessions) this.meters.get(s.id)?.render(s.live && s.dbfs.length ? { peak: s.dbfs, rms: s.dbfs } : null);
    this.meters.get(0)?.render(null);
  }

  /** Handles a click on CLOSE. Why: one listener on the rack serves all modules, also after each new drawing. */
  private click(e: Event): void {
    const t = e.target as HTMLElement;
    const mod = t.closest<HTMLElement>('[data-rtc]');
    if (mod && t.closest('[data-rtc-close]')) webrtc.close(+mod.dataset.rtc!);
  }

  /** Gives the API call of the control under the pointer. Why: the API hover shows the GET and POST of each control. */
  private apiOf(el: Element): ApiTarget | null {
    if (!this.el.contains(el)) return null;
    const h = el as HTMLElement;
    const mod = h.closest<HTMLElement>('[data-rtc]');
    if (!mod || h.dataset?.rtcClose === undefined) return null;
    const id = +mod.dataset.rtc!, s = webrtc.a.sessions.find((x) => x.id === id);
    if (!s) return null;
    const i = webrtc.a.sessions.indexOf(s);
    return {
      module: `WEB RTC ${s.kind === 'whip' ? 'IN' : 'OUT'} ${s.name.toUpperCase()}`,
      does: s.kind === 'whip' ? `A WebRTC peer into the MXL pool as ${s.flow}` : `${s.flow} out to a WebRTC player`,
      control: 'CLOSE', value: s.connected ? 'connected' : 'connecting', range: 'a session id',
      method: 'POST', path: '/api/webrtc', body: { close: id }, read: `/api/webrtc → .sessions[${i}].id`,
    };
  }
}
