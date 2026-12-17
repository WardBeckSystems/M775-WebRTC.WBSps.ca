// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The list of the WebRTC sessions and the TURN URL: what GET /api/webrtc gives.
//!
//! Why a separate file: the shared state is one job. The session threads (session.rs, ingest.rs, egress.rs) write
//! their values here by session id; lib.rs reads it for the API.

use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;
use wbs_rackio::lock;

/// WHIP (a peer sends to the Tap) or WHEP (the Tap sends to a peer). Why: the face and the API name each session.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Kind {
    Whip,
    Whep,
}

/// One session, as GET /api/webrtc gives it. Why: the WEB RTC face draws one module from it.
pub(crate) struct Session {
    pub(crate) id: u64,
    pub(crate) kind: Kind,
    /// WHIP: the peer name (`stn1`); WHEP: the flow that it sends.
    pub(crate) name: String,
    pub(crate) started: Instant,
    pub(crate) connected: bool,
    pub(crate) last_packet: Option<Instant>,
    pub(crate) packets: u64,
    pub(crate) rtt_ms: Option<f64>,
    pub(crate) loss: Option<f32>,
    pub(crate) buffer_ms: u32,
    pub(crate) slips: u64,
    pub(crate) concealed: u64,
    pub(crate) peak: Vec<f32>,
    pub(crate) error: String,
    pub(crate) stop: Arc<AtomicBool>,
}

/// All sessions and the settings. Why: one lock for the list.
#[derive(Default)]
struct State {
    next: u64,
    sessions: Vec<Session>,
    turn: String,
}

/// Gives the one state. Why: the API and the session threads share it.
fn st() -> &'static Mutex<State> {
    static S: OnceLock<Mutex<State>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(State { next: 1, ..State::default() }))
}

/// Adds a session and gives its id and its stop flag. A WHIP session of the same peer stops (a reconnect).
///
/// Why: a turret that connects again must not leave its old session to write the same flow.
pub(crate) fn add(kind: Kind, name: &str) -> (u64, Arc<AtomicBool>) {
    let mut g = lock(st());
    if kind == Kind::Whip {
        for s in g.sessions.iter().filter(|s| s.kind == Kind::Whip && s.name == name) {
            s.stop.store(true, Ordering::Release);
        }
    }
    let id = g.next;
    g.next += 1;
    let stop = Arc::new(AtomicBool::new(false));
    g.sessions.push(Session {
        id,
        kind,
        name: name.to_string(),
        started: Instant::now(),
        connected: false,
        last_packet: None,
        packets: 0,
        rtt_ms: None,
        loss: None,
        buffer_ms: 0,
        slips: 0,
        concealed: 0,
        peak: Vec::new(),
        error: String::new(),
        stop: stop.clone(),
    });
    (id, stop)
}

/// Removes a session from the list. Why: its thread calls this when it ends.
pub(crate) fn remove(id: u64) {
    lock(st()).sessions.retain(|s| s.id != id);
}

/// Stops session `id`. Gives false when there is no such session. Why: POST /api/webrtc `{"close": id}`.
pub(crate) fn close(id: u64) -> bool {
    let g = lock(st());
    g.sessions.iter().find(|s| s.id == id).map(|s| s.stop.store(true, Ordering::Release)).is_some()
}

/// Gives the number of sessions. Why: lib.rs refuses a session above MAX_SESSIONS.
pub(crate) fn count() -> usize {
    lock(st()).sessions.len()
}

/// Changes session `id` with `f` (nothing when it has gone). Why: the session threads write their values.
pub(crate) fn with(id: u64, f: impl FnOnce(&mut Session)) {
    if let Some(s) = lock(st()).sessions.iter_mut().find(|s| s.id == id) {
        f(s);
    }
}

/// Sets the TURN URL (empty: LAN only). Why: POST /api/webrtc `{"turn": …}`.
pub(crate) fn set_turn(t: &str) {
    lock(st()).turn = t.to_string();
}

/// Gives a level in dBFS (−120 for silence), to one decimal. Why: the face's meters read dBFS.
fn dbfs(p: f32) -> f64 {
    if p <= 1e-6 {
        -120.0
    } else {
        ((20.0 * p.log10()) as f64 * 10.0).round() / 10.0
    }
}

/// Gives GET /api/webrtc. Why: lib.rs status().
pub(crate) fn status() -> Value {
    let g = lock(st());
    let now = Instant::now();
    let sessions: Vec<Value> = g
        .sessions
        .iter()
        .map(|s| {
            let age = s.last_packet.map(|t| now.duration_since(t).as_secs_f64());
            json!({
                "id": s.id,
                "kind": if s.kind == Kind::Whip { "whip" } else { "whep" },
                "name": s.name,
                "flow": if s.kind == Kind::Whip { crate::flow_id(&s.name) } else { s.name.clone() },
                "up_s": now.duration_since(s.started).as_secs(),
                "connected": s.connected,
                // Audio in the last 100 ms: the face's lamp is green.
                "live": s.connected && age.is_some_and(|a| a < 0.1),
                "age_s": age.map_or(-1.0, |a| (a * 1000.0).round() / 1000.0),
                "packets": s.packets,
                "rtt_ms": s.rtt_ms,
                "loss": s.loss,
                "buffer_ms": s.buffer_ms,
                "slips": s.slips,
                "concealed": s.concealed,
                "dbfs": s.peak.iter().map(|p| dbfs(*p)).collect::<Vec<_>>(),
                "error": s.error,
            })
        })
        .collect();
    json!({ "host": wbs_net::wbs_host_ip(), "turn": g.turn, "max": crate::MAX_SESSIONS, "sessions": sessions })
}

/// Gives one device for each session: `webrtc-in-<id>` (a sender, M775) or `webrtc-out-<id>` (a player, M775T).
///
/// Why: lib.rs devices(). The id says the direction, so that the board of each module meters its own kind.
pub(crate) fn devices() -> Vec<wbs_plugin::Device> {
    let g = lock(st());
    g.sessions
        .iter()
        .map(|s| {
            let whip = s.kind == Kind::Whip;
            wbs_plugin::Device {
                id: format!("webrtc-{}-{}", if whip { "in" } else { "out" }, s.id),
                label: format!("WEB RTC {} {}", if whip { "IN" } else { "OUT" }, s.name.to_uppercase()),
                kind: if whip { "webrtc-receiver" } else { "webrtc-sender" }.into(),
                on: s.connected,
                writes: if whip { vec![crate::flow_id(&s.name)] } else { vec![] },
                reads: if whip { vec![] } else { vec![s.name.clone()] },
                endpoints: vec!["/api/webrtc".into()],
                extra: json!({ "session": s.id }),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_whip_of_the_same_peer_stops_the_old() {
        let (a, sa) = add(Kind::Whip, "test-reconnect");
        let (b, sb) = add(Kind::Whip, "test-reconnect");
        assert!(sa.load(Ordering::Acquire), "the old session is told to stop");
        assert!(!sb.load(Ordering::Acquire));
        assert!(close(b));
        assert!(sb.load(Ordering::Acquire));
        remove(a);
        remove(b);
        assert!(!close(a), "a removed session cannot be closed");
    }

    #[test]
    fn the_device_id_says_in_or_out() {
        let (a, _) = add(Kind::Whip, "test-device");
        let (b, _) = add(Kind::Whep, "test-flow");
        let d = devices();
        let of = |id: String| d.iter().find(|x| x.id == id).unwrap_or_else(|| panic!("{id}"));
        let (i, o) = (of(format!("webrtc-in-{a}")), of(format!("webrtc-out-{b}")));
        assert_eq!((i.writes.len(), i.reads.len()), (1, 0), "a sender writes its flow");
        assert_eq!((o.writes.len(), o.reads.clone()), (0, vec!["test-flow".to_string()]), "a player reads its flow");
        remove(a);
        remove(b);
    }

    #[test]
    fn levels_in_dbfs() {
        assert_eq!(dbfs(0.0), -120.0);
        assert_eq!(dbfs(1.0), 0.0);
        assert_eq!(dbfs(0.1), -20.0);
    }
}
