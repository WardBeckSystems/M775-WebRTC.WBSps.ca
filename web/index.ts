/*! Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca). */
/**
 * The face of the `WEB RTC` rack (MOIP (Media over Internet Protocol) → `WEB RTC`): one module for each WebRTC session of the Tap.
 *
 * Why: the user asked for it (XTM.WBSps.ca#91, 2026-12-12): raw PCM (Pulse-Code Modulation) stays the primary path of the intercom and the
 * turrets; a WebRTC (Opus) leg runs in the background as a hot standby, and a new MOIP tab `WEB RTC` routes WebRTC
 * audio into the MXL (Media eXchange Layer) pool. This file draws the modules and sends the user's clicks. webrtc.ts holds the state.
 *
 * `WEB RTC IN` (a WHIP peer, one module each):
 * - PEER: yellow, the peer's name (stn1 = turret 1, pnl1 = panel 1, line1 = line 1, or any other name).
 * - The lamp: for a COMS endpoint, the leg that the COMS hears: green A (the PCM), amber B (this WebRTC backup),
 *   red DEAD (both stale). For another peer: green while audio comes, red when not.
 * - The micro POD-22 bars: the peer's two channels.
 * - OUT: its MXL flow, wbs-webrtc-<peer>, for the router and the COMS. "<n> SLIP" in red when the buffer slipped.
 * - CLOSE: ends the session (the peer's page connects again if it wants).
 *
 * `WEB RTC OUT` (a WHEP (WebRTC-HTTP Egress Protocol) player, one module each): INPUT, the flow that it sends; the lamp green while it sends; the
 * bars; CLOSE.
 *
 * With no session, one idle module says NO PEER. The model numbers top right: M775 (IN), M775T (OUT).
 */

import { registerApiHover, type ApiTarget } from '../../src/app/api-hover';
import { dotName, twoLines } from '../../src/views/xtm/lib/dot-name';
import { Pod22Rack8 } from '../../src/meters/pod22';
import { webrtc, flowName, isComsSlot, type RtcSession, type Leg } from './webrtc';
import './webrtc.css';
import { cameraOn, sendCamera, stopCamera } from './contributor';
import { openDotKeyboard } from '../../src/views/xtm/lib/dot-keyboard';
import { tapBase } from '../../src/core/tap-base';
import { escapeMarkup } from '../../src/core/escape-markup';

/** The width of each dot-matrix screen, in characters. Why: all screens on the module have the same width. */
const SCREEN_COLUMNS = 7;
/** Gives a name on two rows of a screen, in whole words. Why: a flow's name is longer than one row. */
const two = (text: string, colour: 'green' | 'red'): string =>
  `<span class="rtc-two">${twoLines(text, SCREEN_COLUMNS).map((row) => dotName(row || ' ', SCREEN_COLUMNS, '', colour)).join('')}</span>`;
/** The CLOSE key. With no session it is there, but it does nothing. Why: the face is the same with a peer and without. */
const closeKey = (on: boolean): string =>
  `<div class="wbs-mod-grp rtc-grow"><button type="button" class="wbs-key"${on ? ' data-rtc-close title="End this session"' : ' disabled title="No session to end"'}>CLOSE</button></div>`;
/** The two bar slots of a session's meter. Why: the Opus track is stereo; Pod22Rack8 fills `[data-meter-ch]`. */
const bars = (id: number): string =>
  `<div class="rc-tx-bars rtc-bars" data-rtc-bars="${id}"><span class="rc-tx-pair"><div class="rc-tx-bar" data-meter-ch="0"></div><div class="rc-tx-bar" data-meter-ch="1"></div></span></div>`;
/**
 * The model numbers (XTM.WBSps.ca#91, 2026-12-13): M775 = `WEB RTC IN` (the intercom's backup receiver), M775T = `WEB RTC`
 * OUT (its transmit variant). Why: the user's numbering rule (2026-12-13, "make suggestions on WBS (Ward-Beck Systems) styling"): a new
 * function takes a free number in its family's range. M775 is free in the M77x intercom/data family (M772 Data
 * Transmit Receive, M773 / M774 Intercom) of tools/module_names.tsv, and in no face.
 */
const RECEIVER_MODEL = 'M775';
const TRANSMITTER_MODEL = 'M775T';
/** The top of a module: WBS, the screw, and the model number. */
const TOP = (model: string): string => `<div class="wbs-mod-top"><span>WBS</span><i class="wbs-screw"></i><span>${model}</span></div>`;

/**
 * Gives the lamp's class and its tip for a WHIP session.
 *
 * Why: a COMS endpoint shows which leg is heard (A green, B amber, DEAD red); another peer shows if audio comes.
 */
function inLamp(session: RtcSession): [string, string] {
  const leg: Leg | undefined = isComsSlot(session.name) ? webrtc.ab[session.name] : undefined;
  if (leg === 'A') return ['lit', `${session.name.toUpperCase()}: the COMS hears leg A (the PCM); this backup is ready`];
  if (leg === 'B') return ['amber', `${session.name.toUpperCase()}: the PCM is stale; the COMS hears this WebRTC backup`];
  if (leg === 'DEAD') return ['bad', `${session.name.toUpperCase()}: both legs are stale; the COMS hears silence`];
  return session.live ? ['lit', 'audio comes'] : ['bad', session.connected ? 'no audio for more than 100 ms' : 'connecting'];
}

/** Gives the RTT (Round-Trip Time) and loss of a session as a tip. Why: the face shows them only on the pointer (less is more). */
const netTip = (session: RtcSession): string =>
  `${session.rtt_ms == null ? 'RTT not measured yet' : `RTT ${session.rtt_ms} ms`}, ${session.loss == null ? 'no loss report yet' : `loss ${Math.round(session.loss * 1000) / 10} %`}, ${session.packets} frames, ${session.concealed} samples concealed, buffer ${session.buffer_ms} ms`;

/** Gives the HTML (HyperText Markup Language) of one `WEB RTC IN` module (a WHIP peer). Why: the face draws the rack again at each change. */
function inHtml(session: RtcSession): string {
  const [lamp, tip] = inLamp(session);
  const slip = session.slips > 0 ? `<span class="rtc-slips" title="${session.slips} slips: the buffer went empty or too full">${dotName(`${session.slips} SLIP`, SCREEN_COLUMNS, '', 'red')}</span>` : '';
  return `<section class="wbs-mod ir-mod rtc-mod rtc-in" data-rtc="${session.id}" aria-label="WebRTC peer ${escapeMarkup(session.name)}">
    ${TOP(RECEIVER_MODEL)}
    <div class="wbs-mod-grp" data-title="PEER" title="${escapeMarkup(`${session.name}: ${netTip(session)}`)}">${dotName(session.name.toUpperCase(), SCREEN_COLUMNS, '', 'yellow')}</div>
    <div class="wbs-mod-grp"><i class="rtc-lamp ${lamp}" title="${escapeMarkup(tip)}"></i></div>
    <div class="wbs-mod-grp rtc-meter">${bars(session.id)}</div>
    <div class="wbs-mod-grp" data-title="OUT" title="${escapeMarkup(`${session.flow}: the MXL flow it writes, for the router and the COMS`)}">${two(session.flow.replace(/^wbs-webrtc-/, 'RTC ').toUpperCase(), session.live ? 'green' : 'red')}${slip}</div>
    ${closeKey(true)}
    <div class="wbs-mod-does">WEB RTC IN</div>
  </section>`;
}

/** Gives the HTML of one `WEB RTC OUT` module (a WHEP player). Why: the face draws the rack again at each change. */
function outHtml(session: RtcSession): string {
  return `<section class="wbs-mod ir-mod rtc-mod rtc-out" data-rtc="${session.id}" aria-label="WebRTC player of ${escapeMarkup(session.flow)}">
    ${TOP(TRANSMITTER_MODEL)}
    <div class="wbs-mod-grp" data-title="INPUT" title="${escapeMarkup(`${webrtc.names[session.flow] ?? session.flow} (${session.flow}): the flow it sends; ${session.error || netTip(session)}`)}">${two(flowName(session.flow, webrtc.names[session.flow]).toUpperCase(), session.live ? 'green' : 'red')}</div>
    <div class="wbs-mod-grp"><i class="rtc-lamp ${session.live ? 'lit' : 'bad'}" title="${escapeMarkup(session.live ? 'sending' : session.error || 'not sending')}"></i></div>
    <div class="wbs-mod-grp rtc-meter">${bars(session.id)}</div>
    ${closeKey(true)}
    <div class="wbs-mod-does">WEB RTC OUT</div>
  </section>`;
}

/** Gives the module of a video contributor. Why: it has a picture as well: its lamp and its flow. */
function videoHtml(session: RtcSession): string {
  return `<section class="wbs-mod ir-mod rtc-mod rtc-video" data-rtc="${session.id}" aria-label="WebRTC video contributor ${escapeMarkup(session.name)}">
    ${TOP(RECEIVER_MODEL)}
    <div class="wbs-mod-grp" data-title="PEER">${dotName(session.name.toUpperCase(), SCREEN_COLUMNS, '', 'yellow')}</div>
    <div class="wbs-mod-grp" data-title="VIDEO" title="${escapeMarkup(session.error || (session.live ? 'picture and sound come' : 'waiting for the gateway'))}"><i class="rtc-lamp ${session.live ? 'lit' : 'bad'}"></i></div>
    <div class="wbs-mod-grp" data-title="PICTURE" title="${escapeMarkup(`${session.video_flow ?? ''}: the MXL video flow the gateway writes`)}">${two(session.video_flow ? 'MXL VIDEO' : '', session.live ? 'green' : 'red')}</div>
    <div class="wbs-mod-grp" data-title="SOUND" title="${escapeMarkup(`${session.flow}: the MXL audio flow the gateway writes`)}">${two(session.flow ? 'MXL AUDIO' : '', session.live ? 'green' : 'red')}</div>
    ${closeKey(true)}
    <div class="wbs-mod-does">VIDEO IN</div>
  </section>`;
}

/** The key that sends this browser's camera; it is lit while it does. */
const cameraKey = (): string =>
  `<div class="wbs-mod-grp"><button type="button" class="wbs-key${cameraOn() ? ' active' : ''}" aria-pressed="${cameraOn()}" data-rtc-camera title="Send the camera and microphone of this browser as a video contributor">CAMERA</button></div>`;

/** Gives the idle module shown when there is no session. Why: the rack is never empty; it says how to connect. */
function idleHtml(): string {
  const tip = webrtc.online ? `A peer connects with WHIP: POST /api/webrtc/whip/<peer> (the SDP offer). A player with WHEP: POST /api/webrtc/whep/<flow>.` : 'The Tap does not answer';
  return `<section class="wbs-mod ir-mod rtc-mod rtc-in ir-idle" aria-label="WebRTC: no peer">
    ${TOP(RECEIVER_MODEL)}
    <div class="wbs-mod-grp" data-title="PEER" title="${escapeMarkup(tip)}">${dotName(webrtc.online ? 'NO PEER' : 'NO TAP', SCREEN_COLUMNS, '', 'red')}</div>
    <div class="wbs-mod-grp"><i class="rtc-lamp"></i></div>
    <div class="wbs-mod-grp rtc-meter">${bars(0)}</div>
    <div class="wbs-mod-grp" data-title="OUT">${two('', 'red')}</div>
    ${cameraKey()}
    ${closeKey(false)}
    <div class="wbs-mod-does">WEB RTC IN</div>
  </section>`;
}

/**
 * The view of the `WEB RTC` rack: it draws the modules, moves the meters and handles the clicks.
 *
 * Why: the XTM (Ward-Beck XTM console) shows this view under MOIP → `WEB RTC`.
 */
export class WebRtcView {
  private meters = new Map<number, Pod22Rack8>();

  constructor(private element: HTMLElement) {}

  /** Connects the view to the state, starts the polls while the view shows and draws the rack. Why: the XTM calls it once. */
  build(): this {
    webrtc.onChange(() => this.render());
    webrtc.onLevels(() => this.levels());
    webrtc.watch(this.element);
    this.render();
    this.element.addEventListener('click', (clickEvent) => this.click(clickEvent));
    registerApiHover((hoveredElement) => this.apiOf(hoveredElement));
    return this;
  }

  /** Draws all modules again and makes their meters. Why: a session came, went, or changed its state. */
  private render(): void {
    const sessionList = webrtc.reply.sessions;
    const mods = sessionList.length ? [...sessionList.filter((session) => session.kind === 'whip').map(inHtml), ...sessionList.filter((session) => session.kind === 'video').map(videoHtml), ...sessionList.filter((session) => session.kind === 'whep').map(outHtml)].join('') : idleHtml();
    this.element.innerHTML = `<div class="wbs-bay ir-bay rtc-bay">${mods}</div>`;
    this.meters = new Map([...this.element.querySelectorAll<HTMLElement>('[data-rtc-bars]')].map((barsElement) => [+barsElement.dataset.rtcBars!, new Pod22Rack8(barsElement, 2, true)]));
    this.levels();
  }

  /** Moves the meters to the levels of the last poll. Why: a session without audio shows no level. */
  private levels(): void {
    for (const session of webrtc.reply.sessions) this.meters.get(session.id)?.render(session.live && session.dbfs.length ? { peak: session.dbfs, rms: session.dbfs } : null);
    this.meters.get(0)?.render(null);
  }

  /** Handles a click on CLOSE. Why: one listener on the rack serves all modules, also after each new drawing. */
  private click(clickEvent: Event): void {
    const target = clickEvent.target as HTMLElement;
    if (target.closest('[data-rtc-camera]')) { this.camera(); return; }
    const moduleElement = target.closest<HTMLElement>('[data-rtc]');
    if (moduleElement && target.closest('[data-rtc-close]')) webrtc.close(+moduleElement.dataset.rtc!);
  }

  /** CAMERA: asks the contributor's name and sends this browser's picture and sound; a second push ends it. */
  private camera(): void {
    if (cameraOn()) { stopCamera(); this.render(); return; }
    if (!webrtc.online) return;
    openDotKeyboard({ title: 'CONTRIBUTOR', value: 'guest1', maximum: 24, done: (name) => void sendCamera(name.toLowerCase(), tapBase()).then(() => this.render(), (error: unknown) => window.alert(`CAMERA: ${error instanceof Error ? error.message : String(error)}`)) });
  }

  /** Gives the API (Application Programming Interface) call of the control under the pointer. Why: the API hover shows the GET and POST of each control. */
  private apiOf(element: Element): ApiTarget | null {
    if (!this.element.contains(element)) return null;
    const hovered = element as HTMLElement;
    const moduleElement = hovered.closest<HTMLElement>('[data-rtc]');
    if (!moduleElement || hovered.dataset?.rtcClose === undefined) return null;
    const id = +moduleElement.dataset.rtc!, session = webrtc.reply.sessions.find((candidate) => candidate.id === id);
    if (!session) return null;
    const sessionIndex = webrtc.reply.sessions.indexOf(session);
    return {
      module: `WEB RTC ${session.kind === 'whip' ? 'IN' : 'OUT'} ${session.name.toUpperCase()}`,
      does: session.kind === 'whip' ? `A WebRTC peer into the MXL pool as ${session.flow}` : `${session.flow} out to a WebRTC player`,
      control: 'CLOSE', value: session.connected ? 'connected' : 'connecting', range: 'a session id',
      method: 'POST', path: '/api/webrtc', body: { close: id }, read: `/api/webrtc → .sessions[${sessionIndex}].id`,
    };
  }
}
