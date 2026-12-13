# WEB RTC

WebRTC (Opus) audio in and out of the MXL pool, for the Ward-Beck Audio Tap and the XTM
([XTM.WBSps.ca#91](https://github.com/WardBeckSystems/XTM.WBSps.ca/issues/91)).

Raw PCM stays the primary path of the intercom and the turrets. A WebRTC leg runs in the background as a hot
standby: a peer sends its audio with WHIP, and the Tap writes it to the MXL flow `wbs-webrtc-<peer>`. The COMS A/B
select (COMS.WBSps.ca `rust/src/failover.rs`) reads `wbs-webrtc-<slot>` as the backup leg of each line, panel and
turret (`line1` … 8, `pnl1` … 8, `stn1` … 8). It switches to B when the PCM's write head is more than 20 ms old,
and back to A after 2 s healthy, with a 5 ms crossfade.

The XTM shows it under **MOIP → WEB RTC**.

## Decisions (XTM.WBSps.ca#91)

| Question | Decision |
|---|---|
| Alignment of the legs | Step on switch. The PCM keeps its latency; the backup is approx. 50 ms later. |
| Turret return | One stereo Opus track (headset L/R, speaker summed in), 128 kb/s, in-band FEC. |
| TURN | LAN only first. An optional TURN URL (`turn`, empty by default) is given to the pages. |
| Opus library | libopus (crate `opus-codec`, built from source, no system library). |
| WebRTC library | `str0m` (sans-IO) with its pure-Rust crypto (no OpenSSL on Windows and macOS). |
| Model number | Not given yet. The model number top right of the modules is empty. |

## The face

**WEB RTC IN** (one module for each WHIP peer):

| Control | What it does |
|---|---|
| PEER (yellow) | The peer's name: `stn1` = turret 1, `pnl1` = panel 1, `line1` = line 1, or another name. The pointer shows RTT, loss, frames, concealed samples and the buffer. |
| The lamp | A COMS endpoint: green = the COMS hears leg A (the PCM), amber = it hears this WebRTC backup, red = both legs are stale. Another peer: green while audio comes, red when not. |
| The bars | The micro POD-22 bars of the peer's two channels. |
| OUT | The MXL flow `wbs-webrtc-<peer>`, for the router and the COMS. "<n> SLIP" in red when the buffer slipped. |
| CLOSE | Ends the session. |

**WEB RTC OUT** (one module for each WHEP player): INPUT (the flow that it sends), the lamp (green while it
sends), the bars, CLOSE.

With no session, one idle module shows NO PEER.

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
| `web/index.ts` | The face: one module for each session |
| `web/webrtc.ts` | The state: the polls of /api/webrtc and /api/coms (`ab`), CLOSE |
| `web/webrtc.css` | The face's layout |

## Licence

Apache License 2.0 (see [LICENSE](LICENSE) and [NOTICE](NOTICE)). © 2016 Tony Kuzub, contributor and maintainer.
