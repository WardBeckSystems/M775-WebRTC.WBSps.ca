# WEB RTC

Two modules that bring WebRTC (Opus) audio into the Ward-Beck Audio Tap and send it out, with no install at the far end
but a web browser ([XTM.WBSps.ca#91](https://github.com/WardBeckSystems/XTM.WBSps.ca/issues/91)).

- **M775 Web RTC In**: one module for each sender (WHIP). Its audio becomes a flow that any module can take.
- **M775T Web RTC Out**: one module for each player (WHEP). It sends one flow of the Tap.

Their first job is the backup of the intercom.

Raw PCM stays the primary path of the intercom and the turrets. A WebRTC leg runs in the background as a hot
standby: a peer sends its audio with WHIP, and the Tap writes it to the MXL flow `wbs-webrtc-<peer>`. The COMS A/B
select (COMS.WBSps.ca `rust/src/failover.rs`) reads `wbs-webrtc-<slot>` as the backup leg of each line, panel and
turret (`line1` … 8, `pnl1` … 8, `stn1` … 8). It switches to B when the PCM's write head is more than 20 ms old,
and back to A after 2 s healthy, with a 5 ms crossfade.

The XTM shows it under **MOIP → WEB RTC**.

## Decisions (XTM.WBSps.ca#91)

Each one is the recommendation of the proposal (its section 5), taken 2026-12-13 (2026|59) so the work could finish.
Say so in the issue to overturn any of them.

| Question | Decision | Why |
|---|---|---|
| Alignment of the legs | Step on switch. The PCM keeps its latency; the backup is approx. 50 ms later. | The primary path must not get slower for a failure that is rare; an intercom takes a 20-60 ms step at a failover. |
| Turret return | One stereo Opus track (headset L/R, speaker summed in), 128 kb/s, in-band FEC. | One track is one jitter buffer and one A/B state per turret. |
| TURN | LAN only first. An optional TURN URL (`turn`, empty by default) is given to the pages. | The turrets are on the plant LAN today; off-site turrets later need only the setting, no code. |
| Opus library | libopus (crate `opus-codec`, built from source, no system library). | Mature, its FEC and loss concealment are proven. Revisit a pure-Rust codec when the Windows/macOS builds must have no C toolchain. |
| WebRTC library | `str0m` (sans-IO) with its pure-Rust crypto (no OpenSSL on Windows and macOS). | It runs in the Tap's own threads and clock, with no async runtime and no system crypto. |
| Model numbers | **M775** = WEB RTC IN, **M775T** = WEB RTC OUT (its transmit variant). | The house numbering rule: a new function takes a free number in its family's range. M775 is free in the M77x intercom/data family (M772 Data Transmit Receive, M773 and M774 Intercom) of the catalogue (`tools/module_names.tsv`) and in every face. |
| Who sends the backup leg | The panel page itself: a turret page (:789n) sends its microphone to `whip/stn<n>`, a line page (:788n) to `whip/line<n>` (`web/backup-leg.ts`). | The proposal's build step 5: "turret pages open their backup leg automatically". A hardware turret's own encoder can send the same WHIP later; the Tap does not care who sends. |

The backup leg of a page: no browser processing (echo cancel, noise suppression, gain are off; the COMS chain does
them on both legs alike); the TURN URL from `GET /api/webrtc`; a try again each 5 s when the Tap is gone. A page
with no microphone access (an http:// origin other than localhost, or a refused permission) sends nothing and says so
once in the console; its PCM leg is not touched.

## Controls

A module comes by itself when a sender or a player connects, and goes when it leaves. With none, one M775 says NO PEER.

**M775, WEB RTC IN**

| Control | What it does |
|---|---|
| PEER (yellow) | The sender's name: `stn1` = turret 1, `pnl1` = panel 1, `line1` = line 1, or another name. Rest the pointer on it for the round trip time, the loss, the frames and the buffer. |
| The lamp | An intercom sender: green = the intercom hears its PCM (leg A), amber = it hears this backup (leg B), red = both are stale. Another sender: green while audio comes, red when not. |
| The bars | The level of its two channels. |
| OUT | Its MXL flow `wbs-webrtc-<peer>`, for any module. "SLIP" in red counts the times that the buffer ran empty or too full. |
| CLOSE | Ends the session. |

**M775T, WEB RTC OUT**

| Control | What it does |
|---|---|
| INPUT | The name of the flow that it sends. |
| The lamp | Green while it sends, red when not. |
| The bars | The level of the flow. |
| CLOSE | Ends the session. |

## API

| Method and path | Body | Answer |
|---|---|---|
| `GET /api/webrtc` | | `{host, turn, max, sessions: [{id, kind, name, flow, up_s, connected, live, age_s, packets, rtt_ms, loss, buffer_ms, slips, concealed, dbfs, error}]}` |
| `POST /api/webrtc/whip/<peer>` | The SDP offer (`application/sdp`), sendonly audio | 201, the SDP answer, `Location: /api/webrtc/session/<id>`. The peer's audio goes to `wbs-webrtc-<peer>`. A new WHIP of the same peer ends the old session. |
| `POST /api/webrtc/whep/<flow>` | The SDP offer, recvonly audio | 201, the SDP answer. The flow (48 kHz; mono goes to both channels, a wider flow gives its first two) is sent as Opus. Refused (409) when the install profile allows no transmission. |
| `POST /api/webrtc` | `{"close": <id>}` | Ends the session. The Tap host has no DELETE, so this replaces WHIP's DELETE. |
| `POST /api/webrtc` | `{"turn": "turn:host:3478"}` | Sets the TURN URL that the pages use (empty: LAN only). |

Peer names: 1 … 24 characters of `a-z`, `0-9` and `-`. Max. 32 sessions.

The answer has one host candidate: the Tap's primary IPv4 (`WBS_MXL_IP` changes it) on a free UDP port.

A browser connects like this:

```js
const pc = new RTCPeerConnection();
pc.addTransceiver(micTrack, { direction: 'sendonly' });
await pc.setLocalDescription(await pc.createOffer());
const r = await fetch(`${tap}/api/webrtc/whip/stn1`, { method: 'POST', headers: { 'Content-Type': 'application/sdp' }, body: pc.localDescription.sdp });
await pc.setRemoteDescription({ type: 'answer', sdp: await r.text() });
```

## Reuse it

- **The audio in any module**: pick the flow `wbs-webrtc-<peer>` in any flow list.
- **Another page or program**: anything that speaks WHIP can send, and anything that speaks WHEP can listen (see API). No
  XTM is needed.
- **The backup leg in your own page**: `openBackupLeg()` in `web/backup-leg.ts`.
- **The Rust code**: crate `wbs-webrtc`. `rust/examples/use_it.rs` shows how to read its state and its flow names.

## Install in the Tap and the XTM

This repository is a submodule of the Tap at `modules/WebRTC.WBSps.ca` and of the XTM at `WebRTC.WBSps.ca`.

- Tap: `Cargo.toml` member `modules/WebRTC.WBSps.ca/rust` and `wbs-webrtc = { path = "modules/WebRTC.WBSps.ca/rust" }`;
  `host/Cargo.toml` `wbs-webrtc.workspace = true`; the host calls `wbs_webrtc::plug()` with the other plugins.
- XTM: the view loads `WebRTC.WBSps.ca/web/index.ts` when the folder is there (`import.meta.glob`). Without it, the
  XTM has no WEB RTC key.

## Files

| File | Its one job |
|---|---|
| `rust/src/lib.rs` | The user request, the WHIP / WHEP answers, POST /api/webrtc, the flow name rule |
| `rust/src/session.rs` | One WebRTC connection: the SDP answer, the UDP socket, the str0m loop |
| `rust/src/ingest.rs` | WHIP in: Opus decode, loss concealment (FEC, PLC), the paced write into `wbs-webrtc-<peer>` |
| `rust/src/egress.rs` | WHEP out: the flow's reader, the Opus encoder, the RTP time |
| `rust/src/fifo.rs` | The jitter buffer between the network and the ring |
| `rust/src/state.rs` | The session list and the TURN URL (GET /api/webrtc) |
| `rust/src/plugin.rs` | The host contract: the routes, the devices, the parameter `webrtc/turn` |
| `rust/examples/use_it.rs` | How to read the state and the flow names from your own code |
| `module.json` | The card of each module: its board in the XTM, its README and the checks read it |
| `web/index.ts` | The face: one module for each session |
| `web/webrtc.ts` | The state: the polls of /api/webrtc and /api/coms (`ab`), CLOSE |
| `web/webrtc.css` | The face's layout |
| `web/backup-leg.ts` | The backup leg of a turret / line page: its microphone to the Tap with WHIP (src/app.ts calls it on a panel page) |
| `test/backup-leg-chrome.mjs` | The backup leg end to end: headless Chrome → a dry-run Tap |

## Test

[TEST.md](TEST.md).

## Licence

Apache License 2.0 (see [LICENSE](LICENSE) and [NOTICE](NOTICE)). © 2016 Tony Kuzub, contributor and maintainer.
