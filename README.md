# WEB RTC

<!-- made:blocks -->
## Block diagrams

Solid lines: audio or data. Dotted lines: side chain or control. What each block does: [BLOCKS.md](BLOCKS.md).

### M775 Web RTC In

```mermaid
flowchart LR
    M775__turn[["TURN URL"]]
    M775__mic(["PEER MICROPHONE"])
    M775__session["WHIP SESSION"]
    M775__decoder["OPUS DECODER"]
    M775__peak>"PEAK METER"]
    M775__buffer["JITTER BUFFER"]
    M775__writer["CLOCKED WRITER"]
    M775__flow(["PEER FLOW"])
    M775__camera(["CAMERA AND MIC"])
    M775__relay[["OFFER RELAY"]]
    M775__mediamtx["MEDIAMTX"]
    M775__gateway["GATEWAY"]
    M775__media(["MXL FLOWS"])
    M775__turn -.-> M775__mic
    M775__mic --> M775__session
    M775__session --> M775__decoder
    M775__decoder --> M775__buffer
    M775__buffer --> M775__writer
    M775__writer --> M775__flow
    M775__decoder --> M775__peak
    M775__camera --> M775__mediamtx
    M775__mediamtx --> M775__gateway
    M775__gateway --> M775__media
    M775__camera -.-> M775__relay
    M775__relay -.-> M775__mediamtx
    M775__relay -.-> M775__gateway
```

### M775T Web RTC Out

```mermaid
flowchart LR
    M775T__source(["SOURCE FLOW"])
    M775T__stereo["STEREO PICK"]
    M775T__peak>"PEAK METER"]
    M775T__encoder["OPUS ENCODER"]
    M775T__session["WHEP SESSION"]
    M775T__player(["WEBRTC PLAYER"])
    M775T__source --> M775T__stereo
    M775T__stereo --> M775T__encoder
    M775T__encoder --> M775T__session
    M775T__session --> M775T__player
    M775T__stereo --> M775T__peak
```

<!-- /made:blocks -->

<!-- made:top -->
| Module | What it does | Live module | Archive document | Core code |
|---|---|---|---|---|
| **M775 Web RTC In** | A WEBRTC SENDER INTO THE TAP | [#webrtc](https://xtm.wbsps.ca/#webrtc) | new module | [wbs-webrtc](https://github.com/WardBeckSystems/M775-WebRTC.WBSps.ca/tree/main/rust/src) |
| **M775T Web RTC Out** | A FLOW OF THE TAP TO A WEBRTC PLAYER | [#webrtc](https://xtm.wbsps.ca/#webrtc) | new module | [wbs-webrtc](https://github.com/WardBeckSystems/M775-WebRTC.WBSps.ca/tree/main/rust/src) |
<!-- /made:top -->

Two modules that bring WebRTC (Opus) audio into the Ward-Beck Audio Tap and send it out, with no install at the far end
but a web browser ([XTM.WBSps.ca#91](https://github.com/WardBeckSystems/XTM.WBSps.ca/issues/91)).

- **M775 Web RTC In**: one module for each sender (WHIP (WebRTC-HTTP Ingestion Protocol)). Its audio becomes a flow that any module can take.
- **M775T Web RTC Out**: one module for each player (WHEP (WebRTC-HTTP Egress Protocol)). It sends one flow of the Tap.

Their first job is the backup of the intercom.

Raw PCM (pulse-code modulation) stays the primary path of the intercom and the turrets. A WebRTC leg runs in the background as a hot
standby: a peer sends its audio with WHIP, and the Tap writes it to the MXL (Media eXchange Layer) flow `wbs-webrtc-<peer>`. The COMS A/B
select (COMS.WBSps.ca `rust/src/failover.rs`) reads `wbs-webrtc-<slot>` as the backup leg of each line, panel and
turret (`line1` … 8, `pnl1` … 8, `stn1` … 8). It switches to B when the PCM's write head is more than 20 ms old,
and back to A after 2 s healthy, with a 5 ms crossfade.

The XTM (Ward-Beck XTM console) shows it under **MOIP → WEB RTC**.

## Manual

<!-- made:manual -->
The same manual is in the console: put the pointer on the module and press **?**.

### M775 Web RTC In

#### What it is for

The M775 shows each person or program that sends sound to the Audio Tap through a browser. WebRTC is the standard that browsers use for live sound and pictures.

#### How it works

There is one module for each sender, which is called a peer. The module comes when the peer connects and goes when it leaves. When nobody is connected, one idle module stays. The sound of a peer is a flow that other modules can take. An intercom panel in a browser uses two paths: a direct path A, and path B over WebRTC as a backup.

#### On the face

| No. | Control | What it does |
|---|---|---|
| 1 | **PEER** | Shows the name of the sender. NO PEER means that nobody is connected. Hold the pointer on it for the delay and the loss. |
| 2 | **Lamp** | Is green while sound comes in. It is red after more than 100 ms without sound. For an intercom panel, green is path A and amber is path B. |
| 3 | **Level bars** | Show the level of the sound of the peer. |
| 4 | **OUT** | Shows the name of the flow in green while the peer is live. SLIP counts the times that the sound came too late. |
| 5 | **CAMERA** | Sends the camera and the microphone of this browser. Push it again to stop. |
| 6 | **CLOSE** | Ends the session of the peer. |
| 7 | **PICTURE and SOUND** | On the module of a peer that sends video. Show the picture format and the sound of a peer that sends video. |

#### How to bring in an announcer from another room

1. Open the drawer of an M7886 turret with its bottom screw.
2. Push POP OUT.
3. Allow the microphone in the new window.
4. Look for the name at PEER on the M775.
5. Pick the flow of OUT in the module that must take the voice.

**Result:** The bars move when the announcer speaks.

#### How to send your own camera

1. Push CAMERA on the idle module.
2. Type a name for the contributor.
3. Allow the camera and the microphone.
4. Look for your name at PEER.

**Result:** A new module with a VIDEO lamp shows your picture and your sound.

#### If something is wrong

| What you see or hear | Why | What to do |
|---|---|---|
| PEER stays at NO PEER after POP OUT. | The browser did not get the microphone. | Open the new window and allow the microphone in the address bar. |
| The lamp is red. | No sound came for more than 100 ms. | Check the network of the peer. Then push CLOSE and connect again. |
| A screen shows NO TAP. | The Audio Tap does not run on this computer. | Start the Ward-Beck Audio Tap. |

#### Good to know

- The Tap takes 32 sessions at most.

### M775T Web RTC Out

#### What it is for

The M775T shows each web player that takes a flow from the Audio Tap. Use it to see who listens and to end a session.

#### How it works

A web player connects with WHEP (WebRTC-HTTP egress protocol), a standard way to receive live sound in a browser. The address has the name of the flow at its end. The module comes when a player connects and goes when it leaves. No key on the console starts it.

#### On the face

| No. | Control | What it does |
|---|---|---|
| 1 | **INPUT** | Shows the flow that the player takes. |
| 2 | **Lamp** | Is green while the Tap sends sound to the player. |
| 3 | **Level bars** | Show the level of what the player gets. |
| 4 | **CLOSE** | Ends the session of the player. |

#### How to listen to a flow in a web player

1. Find the name of the flow in the console.
2. Open a web player that knows WHEP.
3. Type localhost:8467/api/webrtc/whep/ and then the name of the flow.
4. Start the player.
5. Look at the lamp of the M775T.

**Result:** The lamp is green and the player gives the sound that the bars show.

#### If something is wrong

| What you see or hear | Why | What to do |
|---|---|---|
| You do not see an M775T. | No player is connected. | Start the player. The module comes by itself. |
| The player connects, but the bars do not move. | The flow is silent. | Look at the meter of the module that makes the flow. |
<!-- /made:manual -->

## Front

<!-- made:front -->
<img src="docs/front.png" alt="The front of the M775 Web RTC In" height="420">
<!-- /made:front -->

## In its bucket

<!-- made:bucket -->
<img src="docs/bucket.png" alt="The whole bucket: WEBRTC in the XTM" width="100%">
<!-- /made:bucket -->

## Its board

<!-- made:board -->
Hold the model number M775 for 0.6 s: the board opens.

<img src="docs/pcb.png" alt="The board: IN, GUIDE, CIRCUIT, SETTINGS, OUT" width="100%">
<!-- /made:board -->

## How to use

<!-- made:use -->
Open the XTM at [#webrtc](https://xtm.wbsps.ca/#webrtc). The [Ward-Beck Audio Tap](https://github.com/WardBeckSystems/Ward-Beck-Audio-Tap) must run on the same computer.

**M775 Web RTC In**

1. PUSH the bottom screw of an M7886.
2. PUSH POP OUT there. Its own window opens.
3. PUSH Allow when it asks for the microphone.
4. WATCH its name come up at PEER.
5. PICK the flow at OUT in another module.
6. WATCH the bars move when you talk.

**M775T Web RTC Out**

1. TYPE localhost:8467/api/webrtc/whep/<flow> in a web player.
2. WATCH the flow come up at INPUT.
3. WATCH the lamp turn green: it sends.
4. WATCH the bars. The player hears this.
<!-- /made:use -->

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

## A contributor's mix-minus return

A browser contributor sends with WHIP and listens with WHEP. So that it does not hear itself late, its return is a
mix of everything but itself. The [M826 Matrix Mixer](https://github.com/WardBeckSystems/M826-Matrix-Mixer.WBSps.ca)
(MIXERS → MATRIX) makes that mix. For two contributors, `guest1` and `guest2`:

1. Connect both contributors (`POST /api/webrtc/whip/guest1`, `…/guest2`).
2. In the matrix, put `wbs-webrtc-guest1` on input 1 and `wbs-webrtc-guest2` on input 2.
3. Switch on the crosspoint from input 2 to output 1, and from input 1 to output 2. Output n is the return of
   contributor n: leave the crosspoint from input n to output n off.
4. For the program, put each other source of it on a free input and switch it on to outputs 1 and 2. Do not use a
   program mix that already holds a contributor: that contributor then hears itself.
5. Each contributor plays `POST /api/webrtc/whep/wbs-matrix-out<n>`.

```sh
curl -s localhost:8467/api/matrix -d '{"in": 1, "flow": "wbs-webrtc-guest1"}'
curl -s localhost:8467/api/matrix -d '{"in": 2, "flow": "wbs-webrtc-guest2"}'
curl -s localhost:8467/api/matrix -d '{"xp": [2, 1], "on": true}'
curl -s localhost:8467/api/matrix -d '{"xp": [1, 2], "on": true}'
```

The patch stays when a contributor connects again, and after a restart of the Tap. The matrix preset `mixminus` does
step 3 for all sixteen at one time, but it replaces every crosspoint of the matrix.

## Picture and sound from a browser

A video contributor ([XTM.WBSps.ca#276](https://github.com/WardBeckSystems/XTM.WBSps.ca/issues/276)) comes through two
outside programs, run beside the Tap: [MediaMTX](https://mediamtx.org) takes the browser's WHIP and serves it over SRT
(Secure Reliable Transport), and [mxl-srt-gateway](https://github.com/LeeO86/mxl-srt-gateway) calls it and writes MXL
(Media eXchange Layer) video and audio flows. Tried with MediaMTX 1.23.0 and mxl-srt-gateway 1.5.6.

```
browser ──WHIP (media)──> MediaMTX ──SRT──> mxl-srt-gateway ──> MXL flows ──> Tap
browser ──offer──> Tap ──offer──> MediaMTX          (the Tap also makes the gateway's channel)
```

1. Run MediaMTX with `webrtc: yes`, `srt: yes` and `webrtcAdditionalHosts` set to the address that browsers reach.
2. Run the gateway with its output domain (`MXL_OUTPUT_DOMAIN_DIR`) inside the Tap's shared memory folder, so that
   the Tap sees its flows. Give it room: one 720p contributor took several gigabytes of memory.
3. Tell the Tap where they are (there is no default):
   `curl -s localhost:8467/api/webrtc -d '{"video": {"mediamtx": "http://127.0.0.1:8889", "mediamtx_srt": "127.0.0.1:8890", "gateway": "http://127.0.0.1:8120"}}'`
   (`width`, `height`, `rate` set the picture the gateway writes: 1280, 720, "30").
4. The contributor sends H.264 and Opus by WHIP to `POST /api/webrtc/video/whip/<peer>`: the **CAMERA** key of the
   face does this for the browser it runs in.

The face shows the contributor with its VIDEO lamp. CLOSE, or 8 seconds with no picture (the browser went), releases
the gateway's channel and the MediaMTX session. The return is the recipe above, with the contributor's audio flow (the
`flow` of its session in `GET /api/webrtc`) on the matrix input; a return picture is the XTM's MONITOR OUT (X756).

## Ins and outs

<!-- made:io -->
M775: in: nothing; out: audio.

M775T: in: audio; out: nothing.

Control by a protocol: each line of [Parameters](#parameters) has the same path in NMOS IS-12, NMOS IS-07 (a tally), Ember+ and SMPTE ST 2138. By RPC, `webrtc/turn` is `GetWebrtcTurn` and `SetWebrtcTurn`; by OSC, the address `/webrtc/turn`.
<!-- /made:io -->

## API

<!-- made:api -->
The Tap answers on `http://localhost:8467`. The answers below are from a Tap with no settings, cut where "…" stands. Send a body with `curl -s localhost:8467/<route> -d '<body>'`.

**`GET /api/webrtc`**: each session (WHIP or WHEP) with its state, RTT (Round-Trip Time), loss, buffer and levels; the TURN URL (Uniform Resource Locator).

```json
{ "host": "192.0.2.20", "turn": "", "max": 32, "sessions": [] }
```

**`POST /api/webrtc`**. The answer is the new state, as `GET` gives it.

```jsonc
{"turn":""}
```

**`POST /api/webrtc/whip/stn1`**
<!-- /made:api -->

| Method and path | Body | Answer |
|---|---|---|
| `GET /api/webrtc` | | `{host, turn, max, sessions: [{id, kind, name, flow, up_s, connected, live, age_s, packets, rtt_ms, loss, buffer_ms, slips, concealed, dbfs, error}]}` |
| `POST /api/webrtc/whip/<peer>` | The SDP (Session Description Protocol) offer (`application/sdp`), sendonly audio | 201, the SDP answer, `Location: /api/webrtc/session/<id>`. The peer's audio goes to `wbs-webrtc-<peer>`. A new WHIP of the same peer ends the old session. |
| `POST /api/webrtc/whep/<flow>` | The SDP offer, recvonly audio | 201, the SDP answer. The flow (48 kHz; mono goes to both channels, a wider flow gives its first two) is sent as Opus. Refused (409) when the install profile allows no transmission. |
| `POST /api/webrtc/video/whip/<peer>` | The SDP offer with H.264 video | 201, MediaMTX's SDP answer. 409 until the three addresses are set, 502 when a program does not answer. |
| `POST /api/webrtc` | `{"video": {"mediamtx", "mediamtx_srt", "gateway", "width", "height", "rate"}}` | Sets the programs of the video contributors. |
| `POST /api/webrtc` | `{"close": <id>}` | Ends the session. The Tap host has no DELETE, so this replaces WHIP's DELETE. |
| `POST /api/webrtc` | `{"turn": "turn:host:3478"}` | Sets the TURN URL that the pages use (empty: LAN only). |

Peer names: 1 … 24 characters of `a-z`, `0-9` and `-`. Max. 32 sessions. A new session after that gets 503.
A bad peer name, a bad offer or a bad body gets 400.

The answer has one host candidate: the Tap's primary IPv4 (`WBS_MXL_IP` changes it) on a free UDP port.

A browser connects like this:

```js
const pc = new RTCPeerConnection();
pc.addTransceiver(micTrack, { direction: 'sendonly' });
await pc.setLocalDescription(await pc.createOffer());
const r = await fetch(`${tap}/api/webrtc/whip/stn1`, { method: 'POST', headers: { 'Content-Type': 'application/sdp' }, body: pc.localDescription.sdp });
await pc.setRemoteDescription({ type: 'answer', sdp: await r.text() });
```

## Parameters

<!-- made:params -->
| Path | Label | Kind | Range | Unit | Step |  |
|---|---|---|---|---|---|---|
| `webrtc/turn` | WEB RTC · TURN (empty = LAN only) | text | – | – | – | get, set |

All of them, with their values now: `GET /api/params`.
<!-- /made:params -->

## Hooks and handles

<!-- made:hooks -->
### DSP and engine

Crate [`wbs-webrtc`](https://github.com/WardBeckSystems/M775-WebRTC.WBSps.ca/tree/main/rust/src)

| Public item | What it does |
|---|---|
| `fn plug()` | Registers the `WEB RTC` plugin and its signal path, and declares its parameters. |
| `fn params() -> Vec<wbs_plugin::params::Param>` | Gives the `WEB RTC` parameters for the registry: webrtc/…. |
| `const FLOW_PREFIX: &str = "wbs-webrtc-"` | The start of each flow that a WHIP peer writes. |
| `const MAXIMUM_SESSIONS: usize = 32` | The most sessions at one time (WHIP and WHEP together). |
| `fn flow_id(peer: &str) -> String` | Gives the MXL flow of a WHIP peer: `stn1` → `wbs-webrtc-stn1`. |
| `fn status() -> Value` | Gives GET /api/webrtc: each session, the host address of the sessions, and the TURN URL. |

### Face

| Export | File | What it is |
|---|---|---|
| `const slotOfPanel` | [web/backup-leg.ts](web/backup-leg.ts) | Gives the COMS slot of a panel id: M7886.3 → `stn3`, M494.3 (the M7880) → line3, other → ''. |
| `const stereoAnswer` | [web/backup-leg.ts](web/backup-leg.ts) | Gives the answer SDP (Session Description Protocol) with stereo 128 kb/s Opus asked of the sender. |
| `openBackupLeg(panel, base)` | [web/backup-leg.ts](web/backup-leg.ts) | Opens the backup leg of `panel` and keeps it open. |
| `class WebRtcView` | [web/index.ts](web/index.ts) | The view of the `WEB RTC` bucket: it draws the modules, moves the meters and handles the clicks. |
| `const fresh` | [web/webrtc.ts](web/webrtc.ts) | Gives an empty bucket. |
| `const flowName` | [web/webrtc.ts](web/webrtc.ts) | Gives the name of a flow for a small screen: its label with no brand at the start and no format in brackets. |
| `const isComsSlot` | [web/webrtc.ts](web/webrtc.ts) | A COMS endpoint name: line1 … 8, pnl1 … 8, stn1 … 8. |
| `const webrtc` | [web/webrtc.ts](web/webrtc.ts) | The one `WEB RTC` state of the XTM. |

`data-*` handles (the code looks for them): `data-rtc`, `data-rtc-bars`, `data-rtc-close`.

`data-*` marks (the face writes them; the XTM's shell or CSS reads them): `data-meter-ch`, `data-title`.
<!-- /made:hooks -->

## Build with it

<!-- made:build -->
The crate `wbs-webrtc` is a member of the workspace of the [Ward-Beck Audio Tap](https://github.com/WardBeckSystems/Ward-Beck-Audio-Tap), where this repo is `modules/WebRTC.WBSps.ca`. It builds there, not alone. Another crate of the workspace uses it with:

```toml
[dependencies]
wbs-webrtc = { path = "../../WebRTC.WBSps.ca/rust" }
```

The example [rust/examples/use_it.rs](rust/examples/use_it.rs):

```rust
//! Reads the state of `WEB RTC` and the flow name of a peer, as a program in the Tap does (the COMS backup leg).
fn main() {
    // The flow that the peer "stn1" (turret 1) writes after POST /api/webrtc/whip/stn1.
    println!("stn1 writes {}", wbs_webrtc::flow_id("stn1"));

    // The same reply as GET /api/webrtc: the sessions, the most there can be, the TURN URL (Uniform Resource Locator).
    let state = wbs_webrtc::status();
    println!("{} of {} sessions", state["sessions"].as_array().map_or(0, Vec::len), wbs_webrtc::MAXIMUM_SESSIONS);

    // The setting that the Tap offers for control: webrtc/turn.
    println!("{} parameter", wbs_webrtc::params().len());
}
```

Build and test:

```sh
git clone --recurse-submodules https://github.com/WardBeckSystems/Ward-Beck-Audio-Tap && cd Ward-Beck-Audio-Tap
cargo test -p wbs-webrtc
cargo run -p wbs-webrtc --example use_it

# the face, in the XTM
git clone --recurse-submodules https://github.com/WardBeckSystems/XTM.WBSps.ca && cd XTM.WBSps.ca
npm install && npx vite
```
<!-- /made:build -->

## Reuse it

<!-- made:reuse -->
- **As a Tap plugin**: `wbs-webrtc` plugs into the Audio Tap. Put it in the dependencies of `host/`; the host finds its `plug()`. Leave it out, and the Tap runs without it.
- **As a face**: the XTM mounts this repo as `WebRTC.WBSps.ca/`. The face imports the parts that it shares (the module shell, the dot screens) from the `src/` of the XTM, so it runs inside the XTM or a page with that folder.
- **Licence**: Apache 2.0 ([LICENSE](LICENSE), [NOTICE](NOTICE)). Keep the notices. Ward-Beck Systems is a trademark; the licence does not cover the name.
<!-- /made:reuse -->

- **The audio in any module**: pick the flow `wbs-webrtc-<peer>` in any flow list.
- **Another page or program**: anything that speaks WHIP can send, and anything that speaks WHEP can listen (see API). No
  XTM is needed.
- **The backup leg in your own page**: `openBackupLeg()` in `web/backup-leg.ts`.
- **The Rust code**: crate `wbs-webrtc`. `rust/examples/use_it.rs` shows how to read its state and its flow names.

## Test

<!-- made:test -->
The tests and the procedure by hand: [TEST.md](TEST.md). From the XTM's folder:

```sh
node tools/module-test.mjs WebRTC.WBSps.ca
```
<!-- /made:test -->

## MIDI 2.0

MIDI (Musical Instrument Digital Interface) 2.0: see [midi/README.md](midi/README.md) and
[midi/profile.json](midi/profile.json). The profile is a draft. It has one parameter, `webrtc/turn`.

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

## Install in the Tap and the XTM

This repository is a submodule of the Tap at `modules/WebRTC.WBSps.ca` and of the XTM at `WebRTC.WBSps.ca`.

- Tap: `Cargo.toml` member `modules/WebRTC.WBSps.ca/rust` and `wbs-webrtc = { path = "modules/WebRTC.WBSps.ca/rust" }`;
  `host/Cargo.toml` `wbs-webrtc.workspace = true`; the host calls `wbs_webrtc::plug()` with the other plugins.
- XTM: the view loads `WebRTC.WBSps.ca/web/index.ts` when the folder is there (`import.meta.glob`). Without it, the
  XTM has no WEB RTC key.

To deploy:

1. Build the Tap with `cargo build --release`.
2. Install the Tap on Linux with `bash linux/install.sh`, on macOS with `bash macos/install.sh`. The install
   profile must permit transmission for M775T.
3. Build the XTM face with `npm install` and then `npm run build`.

## Files

| File | Its one job |
|---|---|
| `rust/src/lib.rs` | The user request, the WHIP / WHEP answers, POST /api/webrtc, the flow name rule |
| `rust/src/session.rs` | One WebRTC connection: the SDP answer, the UDP socket, the str0m loop |
| `rust/src/ingest.rs` | WHIP in: Opus decode, loss concealment (FEC, PLC), the paced write into `wbs-webrtc-<peer>` |
| `rust/src/egress.rs` | WHEP out: the flow's reader, the Opus encoder, the RTP time |
| `rust/src/fifo.rs` | The jitter buffer between the network and the ring |
| `rust/src/video.rs` | A browser's picture and sound through MediaMTX and mxl-srt-gateway |
| `web/contributor.ts` | This browser's camera and microphone to the Tap |
| `test/video-contributor-chrome.mjs` | The video contributor end to end, with the two programs |
| `rust/src/state.rs` | The session list and the TURN URL (GET /api/webrtc) |
| `rust/src/plugin.rs` | The host contract: the routes, the devices, the parameter `webrtc/turn` |
| `rust/examples/use_it.rs` | How to read the state and the flow names from your own code |
| `module.json` | The card of each module: its board in the XTM, its README and the checks read it |
| `web/index.ts` | The face: one module for each session |
| `web/webrtc.ts` | The state: the polls of /api/webrtc and /api/coms (`ab`), CLOSE |
| `web/webrtc.css` | The face's layout |
| `web/backup-leg.ts` | The backup leg of a turret / line page: its microphone to the Tap with WHIP (src/app.ts calls it on a panel page) |
| `test/backup-leg-chrome.mjs` | The backup leg end to end: headless Chrome → a dry-run Tap |

## Test this repository alone

A clone of this repository is enough: the shared crates come from git. On Linux, first install `libasound2-dev libudev-dev pkg-config`.

```sh
cargo test --locked --manifest-path rust/Cargo.toml
```

## Licence

Apache License 2.0 (see [LICENSE](LICENSE) and [NOTICE](NOTICE)). © 2016 Tony Kuzub, contributor and maintainer.
