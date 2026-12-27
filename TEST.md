# Test: WEB RTC

## Automated test

From a clone of this repository alone: `node test/run.mjs` (it fetches the shell that
[module-interface.json](module-interface.json) names and writes `test/results/`; the guide is "Test a module" in the XTM's
[docs/SDK.md](https://github.com/WardBeckSystems/XTM.WBSps.ca/blob/main/docs/SDK.md#test-a-module)).

Run this command in the XTM ([XTM.WBSps.ca](https://github.com/WardBeckSystems/XTM.WBSps.ca)):

```sh
node tools/module-test.mjs WebRTC.WBSps.ca
```

The command uses [test/module-test.json](test/module-test.json). It checks these items:

| Check | What it checks |
|---|---|
| `cargo test -p wbs-webrtc` | Peer names and the flow name rule. A WHIP offer gets a recvonly Opus answer with a host candidate, and the client takes it; a WHEP offer gets a sendonly answer; a bad offer is refused (400, not 500). End to end on this machine: ICE, DTLS, SRTP, and 10 Opus frames from a client into a session. The decoder: frames in order give 20 ms each; a lost frame is concealed (FEC and PLC) with no hole; a late frame gives nothing. The jitter buffer: frames ±10 ms late pass with no slip; an underrun and an overrun each count one. A new WHIP of the same peer stops the old session. The end of the old session leaves the new session's flow of the same peer in the list. The routes and POST `close` / `turn`. |
| The XTM, headless, on MOIP → WEB RTC | At least 1 module (`.rtc-in`: NO PEER, or NO TAP) |
| The same view with a made-up reply of the Tap | Turret 1 heard on its backup and a guest (two M775), and a player of the master (M775T): the name on each screen |
| `GET /api/webrtc` (only when the Tap answers) | The keys `host`, `turn`, `max`, `sessions` |

The backup leg of a panel page (it starts headless Chrome with a fake microphone and its own dry-run Tap on a spare
port; run it by hand from the XTM root):

```sh
node WebRTC.WBSps.ca/test/backup-leg-chrome.mjs --tap-bin ../Ward-Beck-Audio-Tap/target/release/ward-beck-audio-tap
```

It checks the slot of each panel id (M7886.1 → stn1, M494.8 → line8) and the stereo 128 kb/s answer, then runs
`web/backup-leg.ts` as turret 1's page. It passes when the Tap lists `stn1` writing `wbs-webrtc-stn1`, live, with at
least 50 Opus frames. 2026-12-13: PASS, 55 frames in 1.0 s, buffer 54 ms.

A real browser as the WHIP peer (it starts headless Chrome; run it by hand):

```sh
cargo test -p wbs-webrtc -- --ignored chrome
```

Chrome sends an oscillator as Opus to a session on this machine. The test passes at 50 frames.

The mix-minus return of two browser contributors (it starts headless Chrome and its own dry-run Tap on a spare port;
run it by hand from this folder, inside the Tap repository):

```sh
node test/contributor-return-chrome.mjs --tap-bin ../../target/release/ward-beck-audio-tap
```

It runs the steps of [README.md](README.md#a-contributors-mix-minus-return) with a 500 Hz and a 3000 Hz contributor. It
passes when each return holds the other contributor's tone at least 30 decibels above its own, also after one
contributor connects again. 2026-12-25: 8 of 8 runs passed on a busy computer. Before the fix of that day, a run could fail: the end of the
old session removed the new flow of the same peer.

## Test by hand

You need a Tap with this plugin, and the COMS.

1. Open MOIP → WEB RTC. Make sure that one module shows NO PEER.
2. On a second machine on the LAN, open a page that sends its microphone with WHIP to
   `http://<tap>:8467/api/webrtc/whip/stn1` (see the example in [README.md](README.md#api)).
3. Make sure that a WEB RTC IN module shows STN1 in yellow, the bars move, and OUT shows `RTC STN1` in green.
   `GET /api/webrtc` gives the session with `rtt_ms` and `loss`.
4. Open INTERCOM. With turret 1's PCM working, make sure that the lamp on the WEB RTC module is green (leg A).
5. Stop turret 1's PCM (unplug its AES67 stream). Make sure that the lamp goes amber within 20 ms and the turret is
   still heard (leg B). Start the PCM again. Make sure that the lamp goes green after 2 s.
6. Close the page on the second machine. Make sure that the module goes within 30 s, and that the lamp of turret 1
   is not amber while its PCM works.
7. WHEP: open a page that plays `POST /api/webrtc/whep/<flow>` of a tone flow. Make sure that a WEB RTC OUT module
   shows the flow, the lamp is green and the tone plays.

Last test by hand: not done yet. 2026-12-13: the Chrome test above passed on this machine (58 Opus frames in 3.1 s);
the face was seen headless with the Tap shut out (one module, NO TAP).

## Test this repository alone

A clone of this repository is enough: the shared crates come from git. On Linux, first install `libasound2-dev libudev-dev pkg-config`.

```sh
cargo test --locked --manifest-path rust/Cargo.toml
```

## Video contributor (XTM#276)

- `cargo test -p wbs-webrtc` (stand-ins for MediaMTX and the gateway).
- With MediaMTX and mxl-srt-gateway running, the gateway's output domain inside an own folder of /dev/shm:
  `node test/video-contributor-chrome.mjs --tap-bin <Tap>/target/debug/ward-beck-audio-tap --domain-base /dev/shm/x --mediamtx http://127.0.0.1:8889 --mediamtx-srt <host as the gateway reaches it>:8890 --gateway http://127.0.0.1:8120`
- By hand (not done): a real camera and microphone on a second computer; the lip-sync by eye; CLOSE; unplug the network.
