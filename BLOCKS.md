# Block diagrams: WebRTC.WBSps.ca

Written from `blocks.json` by `tools/block_diagrams.py`; do not edit by hand. Solid lines: audio or data. Dotted lines: side chain or control.

## M775 Web RTC In

Read from: [rust/src/session.rs](rust/src/session.rs), [rust/src/ingest.rs](rust/src/ingest.rs), [rust/src/egress.rs](rust/src/egress.rs), [rust/src/fifo.rs](rust/src/fifo.rs), [rust/src/video.rs](rust/src/video.rs), [rust/src/lib.rs](rust/src/lib.rs), [rust/src/plugin.rs](rust/src/plugin.rs), [web/backup-leg.ts](web/backup-leg.ts), [web/contributor.ts](web/contributor.ts)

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

| Block | Role | What it does | Parameters |
|---|---|---|---|
| TURN URL | control | given to the panel page before it connects (TURN, Traversal Using Relays around NAT); empty is local network only | `webrtc/turn` |
| PEER MICROPHONE | input | a panel page's backup leg: stereo Opus at 128 kbit/s, inband FEC (forward error correction), no browser processing | – |
| WHIP SESSION | processor | WHIP (WebRTC-HTTP Ingestion Protocol): ICE, DTLS and RTP over one UDP port; no connection in 15 s ends it | – |
| OPUS DECODER | processor | 48 kHz stereo; a gap (at most 1 s) is filled by FEC and concealment | – |
| PEAK METER | meter | peak of each channel | – |
| JITTER BUFFER | delay | one packet plus 30 ms; cut back when 100 ms over; silence after an underrun until full again | – |
| CLOCKED WRITER | processor | blocks of at least 5 ms on the media clock; stops 60 ms after the last packet | – |
| PEER FLOW | output | wbs-webrtc-<peer>, 2 channels at 48 kHz | – |
| CAMERA AND MIC | input | a contributing browser: 1280 x 720, 30 frames a second asked; the offer must have H.264 | – |
| OFFER RELAY | control | the Tap makes the gateway channel and passes the browser's offer to MediaMTX (a media server) | – |
| MEDIAMTX | processor | takes the WHIP media; the gateway reads it by SRT (Secure Reliable Transport), 120 ms latency | – |
| GATEWAY | processor | makes the flows at the set size and rate (default 1280 x 720, 30); watched every 500 ms | – |
| MXL FLOWS | output | a video flow and an audio flow, named by the gateway | – |

## M775T Web RTC Out

Read from: [rust/src/session.rs](rust/src/session.rs), [rust/src/ingest.rs](rust/src/ingest.rs), [rust/src/egress.rs](rust/src/egress.rs), [rust/src/fifo.rs](rust/src/fifo.rs), [rust/src/video.rs](rust/src/video.rs), [rust/src/lib.rs](rust/src/lib.rs), [rust/src/plugin.rs](rust/src/plugin.rs), [web/backup-leg.ts](web/backup-leg.ts), [web/contributor.ts](web/contributor.ts)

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

| Block | Role | What it does | Parameters |
|---|---|---|---|
| SOURCE FLOW | input | the flow in the WHEP address, 48 kHz only | – |
| STEREO PICK | processor | channels 1 and 2; a mono flow goes to both | – |
| PEAK METER | meter | peak of the two channels | – |
| OPUS ENCODER | processor | 20 ms frames, 128 kbit/s, inband FEC (forward error correction) for 10 percent loss | – |
| WHEP SESSION | processor | WHEP (WebRTC-HTTP Egress Protocol): ICE, DTLS and RTP; nothing is sent until connected | – |
| WEBRTC PLAYER | output | the remote browser or player | – |
