// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! WEB RTC: WebRTC (Opus) audio in and out of the MXL pool (crate wbs-webrtc, XTM.WBSps.ca#91).
//!
//! The user request (2026-12-12): raw PCM stays the primary path of the intercom and the turrets. A WebRTC (Opus)
//! leg runs in the background as a hot standby. A new MOIP tab, WEB RTC, routes WebRTC audio into the MXL pool as
//! `wbs-webrtc-<peer>` flows, with `/api/webrtc` and WHIP / WHEP.
//!
//! - WHIP in (`POST /api/webrtc/whip/<peer>`, body: the browser's SDP offer): the peer's Opus audio is decoded
//!   and written to the MXL flow `wbs-webrtc-<peer>` (48 kHz, 2 channels). A turret `stn1` writes
//!   `wbs-webrtc-stn1`, which the COMS A/B select reads as its backup leg (COMS.WBSps.ca `failover.rs`).
//! - WHEP out (`POST /api/webrtc/whep/<flow>`, body: the browser's SDP offer): the MXL flow is encoded to Opus and
//!   sent to the browser.
//! - `GET /api/webrtc`: each session (WHIP or WHEP) with its state, RTT, loss, buffer and levels; the TURN URL.
//! - `POST /api/webrtc` `{"close": <id>}` ends a session (the Tap host has no DELETE). `{"turn": "<url>"}` sets the
//!   TURN URL that the pages give to their RTCPeerConnection (empty: LAN only).
//!
//! The decisions (XTM.WBSps.ca#91, the plan's recommendations): step on switch (no alignment of the legs); the
//! turret return is one stereo Opus track at 128 kb/s; LAN only first, TURN optional; Opus by libopus.
//!
//! Files: `session.rs` (the WebRTC connection), `ingest.rs` (WHIP → flow), `egress.rs` (flow → WHEP),
//! `fifo.rs` (the jitter buffer), `state.rs` (the session list), `plugin.rs` (the host contract).

mod egress;
mod fifo;
mod ingest;
mod plugin;
mod session;
mod state;

// Two lines: the host build.rs finds a plugin by the line `pub use plugin::plug;`.
pub use plugin::params;
pub use plugin::plug;

use serde_json::{json, Map, Value};
use wbs_plugin::reply::json_error;
use wbs_plugin::{Reply, RouteResult};

/// The start of each flow that a WHIP peer writes. Why: the COMS A/B select opens `wbs-webrtc-<slot>`.
pub const FLOW_PREFIX: &str = "wbs-webrtc-";

/// The most sessions at one time (WHIP and WHEP together).
///
/// Why: each session has a thread, a UDP socket and an Opus codec. 24 turrets and panels and a few monitors fit.
pub const MAX_SESSIONS: usize = 32;

/// Gives the MXL flow of a WHIP peer: `stn1` → `wbs-webrtc-stn1`. Why: one name rule for the Tap and the COMS.
pub fn flow_id(peer: &str) -> String {
    format!("{FLOW_PREFIX}{peer}")
}

/// True when `p` is a usable peer name: 1 … 24 characters of a-z, 0-9 and "-".
///
/// Why: the name goes into a flow id, a folder name in shared memory. Other characters are refused.
pub(crate) fn valid_peer(p: &str) -> bool {
    (1..=24).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Gives GET /api/webrtc: each session, the host address of the sessions, and the TURN URL.
///
/// Why: the WEB RTC face draws one module for each session; a page reads `turn` before it connects.
pub fn status() -> Value {
    state::status()
}

/// Answers `POST /api/webrtc/whip/<peer>`: it accepts the browser's offer, starts the session and gives the answer.
///
/// Why: WHIP (RFC 9725) is one POST of an SDP offer, answered with 201 and the SDP answer.
pub(crate) fn whip(peer: &str, offer: &str) -> RouteResult {
    if !valid_peer(peer) {
        return Ok(json_error(400, "the peer name: 1 … 24 characters of a-z, 0-9 and -"));
    }
    start(state::Kind::Whip, peer, offer)
}

/// Answers `POST /api/webrtc/whep/<flow>`: it accepts the browser's offer and sends the flow to it.
///
/// Why: WHEP is the same exchange as WHIP, for a player. The install profile can forbid transmission.
pub(crate) fn whep(flow: &str, offer: &str) -> RouteResult {
    if flow.is_empty() || flow.contains('/') || flow.contains("..") {
        return Ok(json_error(400, "the flow id"));
    }
    if let Some(why) = wbs_common::profile::refuse_transmit() {
        return Ok(wbs_plugin::reply::refused(&why));
    }
    start(state::Kind::Whep, flow, offer)
}

/// Makes the session of a WHIP or WHEP offer and gives 201 with the SDP answer.
///
/// Why: WHIP and WHEP differ only in the media of the session (ingest.rs or egress.rs).
fn start(kind: state::Kind, name: &str, offer: &str) -> RouteResult {
    if state::count() >= MAX_SESSIONS {
        return Ok(json_error(503, &format!("{MAX_SESSIONS} sessions already")));
    }
    let (rtc, socket, answer) = match session::open(offer) {
        Ok(v) => v,
        Err(e) => return Ok(json_error(400, &e)),
    };
    let (id, stop) = state::add(kind, name);
    let media: Box<dyn session::Media> = match kind {
        state::Kind::Whip => Box::new(ingest::Ingest::new(id, name)),
        state::Kind::Whep => Box::new(egress::Egress::new(id, name)),
    };
    session::spawn(id, rtc, socket, media, stop);
    let headers = vec![
        ("Content-Type".to_string(), "application/sdp".to_string()),
        ("Location".to_string(), format!("/api/webrtc/session/{id}")),
        ("Access-Control-Expose-Headers".to_string(), "Location".to_string()),
    ];
    Ok(Reply::Raw(201, headers, answer.into_bytes()))
}

/// Applies POST /api/webrtc: `{"close": <id>}` ends a session; `{"turn": "<url>"}` sets the TURN URL.
///
/// Why: the Tap host has no DELETE method, so the end of a WHIP / WHEP session is a POST.
pub(crate) fn post(d: &Map<String, Value>) -> Result<Value, String> {
    if let Some(id) = d.get("close") {
        let id = id.as_u64().ok_or("close: a session id")?;
        if !state::close(id) {
            return Err(format!("no session {id}"));
        }
    }
    if let Some(t) = d.get("turn") {
        let t = t.as_str().ok_or("turn: a text")?.trim();
        if !(t.is_empty() || t.starts_with("turn:") || t.starts_with("turns:")) {
            return Err("turn: empty, or a turn: / turns: URL".into());
        }
        state::set_turn(t);
    }
    Ok(json!(status()))
}

/// Gives one device for each session. Why: /api/plugins, IS-12 and the schematic list the WebRTC peers.
pub(crate) fn devices() -> Vec<wbs_plugin::Device> {
    state::devices()
}

#[cfg(test)]
mod tests {
    #[test]
    fn peer_names() {
        for ok in ["stn1", "pnl8", "line3", "ifb-2", "a"] {
            assert!(super::valid_peer(ok), "{ok}");
        }
        for bad in ["", "STN1", "stn 1", "../x", "stn/1", "abcdefghijklmnopqrstuvwxy"] {
            assert!(!super::valid_peer(bad), "{bad}");
        }
        assert_eq!(super::flow_id("stn1"), "wbs-webrtc-stn1");
    }
}
