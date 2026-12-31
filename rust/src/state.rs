// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The list of the WebRTC sessions and the TURN URL (Uniform Resource Locator): what GET /api/webrtc gives.
//!
//! Why a separate file: the shared state is one job. The session threads (session.rs, ingest.rs, egress.rs) write
//! their values here by session id; lib.rs reads it for the API (Application Programming Interface).

use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;
use wbs_rackio::lock;

/// Video: a browser sends picture and sound through the outside gateway (video.rs). Else
/// WHIP (a peer sends to the Tap) or WHEP (WebRTC-HTTP Egress Protocol) (the Tap sends to a peer). Why: the face and the API name each session.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Kind {
    Whip,
    Whep,
    Video,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Whip => "whip",
            Kind::Whep => "whep",
            Kind::Video => "video",
        }
    }
}

/// One session, as GET /api/webrtc gives it. Why: the `WEB RTC` face draws one module from it.
#[derive(Clone)]
pub(crate) struct Session {
    pub(crate) id: u64,
    pub(crate) kind: Kind,
    /// WHIP: the peer name (`stn1`); WHEP: the flow that it sends.
    pub(crate) name: String,
    pub(crate) started: Instant,
    pub(crate) connected: bool,
    pub(crate) last_packet: Option<Instant>,
    pub(crate) packets: u64,
    pub(crate) round_trip_milliseconds: Option<f64>,
    pub(crate) loss: Option<f32>,
    pub(crate) buffer_milliseconds: u32,
    pub(crate) slips: u64,
    pub(crate) concealed: u64,
    pub(crate) peak: Vec<f32>,
    pub(crate) error: String,
    pub(crate) stop: Arc<AtomicBool>,
    /// Video only: the flows that the gateway writes.
    pub(crate) video_flow: String,
    pub(crate) audio_flow: String,
}

/// All sessions and the settings. Why: one lock for the list.
#[derive(Clone, Default)]
struct State {
    next: u64,
    sessions: Vec<Session>,
    turn: String,
}

/// Gives the one state. Why: the API and the session threads share it.
fn shared_state() -> &'static Mutex<State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(State { next: 1, ..State::default() }))
}

/// Adds a session and gives its id and its stop flag. A WHIP session of the same peer stops (a reconnect).
///
/// Why: a turret that connects again must not leave its old session to write the same flow.
pub(crate) fn add(kind: Kind, name: &str) -> (u64, Arc<AtomicBool>) {
    let mut state = lock(shared_state());
    if kind != Kind::Whep {
        for session in state.sessions.iter().filter(|session| session.kind == kind && session.name == name) {
            session.stop.store(true, Ordering::Release);
        }
    }
    let id = state.next;
    state.next += 1;
    let stop = Arc::new(AtomicBool::new(false));
    state.sessions.push(Session {
        id,
        kind,
        name: name.to_string(),
        started: Instant::now(),
        connected: false,
        last_packet: None,
        packets: 0,
        round_trip_milliseconds: None,
        loss: None,
        buffer_milliseconds: 0,
        slips: 0,
        concealed: 0,
        peak: Vec::new(),
        error: String::new(),
        stop: stop.clone(),
        video_flow: String::new(),
        audio_flow: String::new(),
    });
    (id, stop)
}

/// Tells if a video session of `peer` newer than `id` is in the list. Why: it then keeps the gateway's channel.
pub(crate) fn newer_video(peer: &str, id: u64) -> bool {
    lock(shared_state()).sessions.iter().any(|session| session.kind == Kind::Video && session.name == peer && session.id > id)
}

/// Removes a session from the list. Why: its thread calls this when it ends.
pub(crate) fn remove(id: u64) {
    lock(shared_state()).sessions.retain(|session| session.id != id);
}

/// Stops session `id`. Gives false when there is no such session. Why: POST /api/webrtc `{"close": id}`.
pub(crate) fn close(id: u64) -> bool {
    let state = lock(shared_state());
    state.sessions.iter().find(|session| session.id == id).map(|session| session.stop.store(true, Ordering::Release)).is_some()
}

/// Gives the number of sessions. Why: lib.rs refuses a session above MAXIMUM_SESSIONS.
pub(crate) fn count() -> usize {
    lock(shared_state()).sessions.len()
}

/// Changes session `id` with `f` (nothing when it has gone). Why: the session threads write their values.
pub(crate) fn with(id: u64, change: impl FnOnce(&mut Session)) {
    if let Some(session) = lock(shared_state()).sessions.iter_mut().find(|session| session.id == id) {
        change(session);
    }
}

/// Sets the TURN URL (empty: LAN (Local Area Network) only). Why: POST /api/webrtc `{"turn": …}`.
pub(crate) fn set_turn(turn_url: &str) {
    lock(shared_state()).turn = turn_url.to_string();
}

/// Gives a level in dBFS (−120 for silence), to one decimal. Why: the face's meters read dBFS.
fn dbfs(peak: f32) -> f64 {
    if peak <= 1e-6 {
        -120.0
    } else {
        ((20.0 * peak.log10()) as f64 * 10.0).round() / 10.0
    }
}

/// Gives GET /api/webrtc. Why: lib.rs status().
pub(crate) fn status() -> Value {
    // The session threads wait for this lock: it is held for the copy only.
    let state = lock(shared_state()).clone();
    let now = Instant::now();
    let sessions: Vec<Value> = state
        .sessions
        .iter()
        .map(|session| {
            let age = session.last_packet.map(|last_packet_time| now.duration_since(last_packet_time).as_secs_f64());
            json!({
                "id": session.id,
                "kind": session.kind.name(),
                "name": session.name,
                "flow": match session.kind {
                    Kind::Whip => crate::flow_id(&session.name),
                    Kind::Whep => session.name.clone(),
                    Kind::Video => session.audio_flow.clone(),
                },
                "video_flow": session.video_flow,
                "up_s": now.duration_since(session.started).as_secs(),
                "connected": session.connected,
                // Audio in the last 100 milliseconds: the face's lamp is green.
                // A video contributor: the gateway was running at the last look.
                "live": session.connected && age.is_some_and(|age_seconds| age_seconds < if session.kind == Kind::Video { 1.5 } else { 0.1 }),
                "age_s": age.map_or(-1.0, |age_seconds| (age_seconds * 1000.0).round() / 1000.0),
                "packets": session.packets,
                "rtt_ms": session.round_trip_milliseconds,
                "loss": session.loss,
                "buffer_ms": session.buffer_milliseconds,
                "slips": session.slips,
                "concealed": session.concealed,
                "dbfs": session.peak.iter().map(|peak| dbfs(*peak)).collect::<Vec<_>>(),
                "error": session.error,
            })
        })
        .collect();
    json!({ "host": wbs_net::wbs_host_ip(), "video": crate::video::settings_json(), "turn": state.turn, "max": crate::MAXIMUM_SESSIONS, "sessions": sessions })
}

/// Gives one device for each session: `webrtc-in-<id>` (a sender, M775) or `webrtc-out-<id>` (a player, M775T).
///
/// Why: lib.rs devices(). The id says the direction, so that the board of each module meters its own kind.
pub(crate) fn devices() -> Vec<wbs_plugin::Device> {
    // The session threads wait for this lock: it is held for the copy only.
    let state = lock(shared_state()).clone();
    state.sessions
        .iter()
        .map(|session| {
            let (direction, shown, kind, writes, reads) = match session.kind {
                Kind::Whip => ("in", "IN", "webrtc-receiver", vec![crate::flow_id(&session.name)], vec![]),
                Kind::Whep => ("out", "OUT", "webrtc-sender", vec![], vec![session.name.clone()]),
                Kind::Video => ("video", "VIDEO", "webrtc-receiver", [&session.video_flow, &session.audio_flow].into_iter().filter(|flow| !flow.is_empty()).cloned().collect(), vec![]),
            };
            wbs_plugin::Device {
                id: format!("webrtc-{direction}-{}", session.id),
                label: format!("WEB RTC {shown} {}", session.name.to_uppercase()),
                kind: kind.into(),
                on: session.connected,
                writes,
                reads,
                endpoints: vec!["/api/webrtc".into()],
                extra: json!({ "session": session.id }),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_whip_of_the_same_peer_stops_the_old() {
        let (first_session, first_stop) = add(Kind::Whip, "test-reconnect");
        let (second_session, second_stop) = add(Kind::Whip, "test-reconnect");
        assert!(first_stop.load(Ordering::Acquire), "the old session is told to stop");
        assert!(!second_stop.load(Ordering::Acquire));
        assert!(close(second_session));
        assert!(second_stop.load(Ordering::Acquire));
        remove(first_session);
        remove(second_session);
        assert!(!close(first_session), "a removed session cannot be closed");
    }

    #[test]
    fn the_device_id_says_in_or_out() {
        let (sender_session, _) = add(Kind::Whip, "test-device");
        let (player_session, _) = add(Kind::Whep, "test-flow");
        let device_list = devices();
        let of = |id: String| device_list.iter().find(|device| device.id == id).unwrap_or_else(|| panic!("{id}"));
        let (sender_device, player_device) = (of(format!("webrtc-in-{sender_session}")), of(format!("webrtc-out-{player_session}")));
        assert_eq!((sender_device.writes.len(), sender_device.reads.len()), (1, 0), "a sender writes its flow");
        assert_eq!((player_device.writes.len(), player_device.reads.clone()), (0, vec!["test-flow".to_string()]), "a player reads its flow");
        remove(sender_session);
        remove(player_session);
    }

    #[test]
    fn levels_in_dbfs() {
        assert_eq!(dbfs(0.0), -120.0);
        assert_eq!(dbfs(1.0), 0.0);
        assert_eq!(dbfs(0.1), -20.0);
    }
}
