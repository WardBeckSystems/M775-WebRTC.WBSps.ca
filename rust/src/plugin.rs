// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The plugin that connects `WEB RTC` to the Tap host: the routes /api/webrtc, /api/webrtc/whip/<peer>,
//! /api/webrtc/whep/<flow>, the devices, the signal path of the WHIP flows and the parameters.
//!
//! Why a separate file: the host contract (wbs_plugin::Plugin) is one job, apart from the sessions. Used by lib.rs
//! (plug() is re-exported) and by the Tap host, which calls plug().

use wbs_plugin::reply::loads_object;
use wbs_plugin::{json_reply, Plugin, RouteResult};

/// The `WEB RTC` plugin. Why: the host calls its methods for each request and at the start.
struct WebRtcPlugin;

impl Plugin for WebRtcPlugin {
    wbs_plugin::endpoints!();
    fn name(&self) -> &'static str {
        "webrtc"
    }
    fn devices(&self) -> Vec<wbs_plugin::Device> {
        crate::devices()
    }
    fn get(&self, path: &str, _query: &str) -> Option<RouteResult> {
        (path == "/api/webrtc").then(|| Ok(json_reply(&crate::status())))
    }
    fn post(&self, path: &str, body: &str) -> Option<RouteResult> {
        if path == "/api/webrtc" {
            return Some(loads_object(body).and_then(|body_object| crate::post(&body_object)).map(|reply_value| json_reply(&reply_value)));
        }
        if let Some(peer) = path.strip_prefix("/api/webrtc/video/whip/") {
            return Some(crate::video_whip(peer, body));
        }
        if let Some(peer) = path.strip_prefix("/api/webrtc/whip/") {
            return Some(crate::whip(peer, body));
        }
        path.strip_prefix("/api/webrtc/whep/").map(|flow| crate::whep(flow, body))
    }
}

/// The application, as it declares itself (wbs_plugin::shape): its name, model, domain and the MXL (Media eXchange Layer) flows it makes.
///
/// Why: the SDP (Session Description Protocol) and the NMOS (Networked Media Open Specifications) senders tag each flow with its app, its domain and the domain's shape.
pub static APP: wbs_plugin::shape::App = wbs_plugin::shape::App { name: "WEB RTC", model: "M775", domain: wbs_plugin::shape::Domain::Moip, flows: &["wbs-webrtc-"] };

/// Registers the `WEB RTC` plugin and its signal path, and declares its parameters.
///
/// Why: the Tap host calls it once at the start. Without it, /api/webrtc and the parameters do not exist.
pub fn plug() {
    wbs_plugin::shape::declare(&APP);
    wbs_plugin::register(&WebRtcPlugin);
    wbs_plugin::path::provide(hop);
    wbs_plugin::params::declare(params());
}

/// Gives the signal path of a WHIP flow `wbs-webrtc-<peer>` (wbs_plugin::path) from the sessions now.
///
/// Why: user, 2026-12-19: "contract that all modules and DSP (Digital Signal Processing) use the SDP addition mechanism to show flow and
/// construction of flow". `hop_in` does the work on a status value; the tests give their own.
fn hop(flow: &str) -> Option<wbs_plugin::path::Hop> {
    // Why the test first: the signal map (XTM (Ward-Beck XTM console) #25) asks each lookup for every flow of the Tap.
    let peer = flow.strip_prefix(crate::FLOW_PREFIX)?;
    if !crate::valid_peer(peer) {
        return None;
    }
    hop_in(&crate::status(), flow)
}

/// Gives the signal path of a WHIP flow from the status `status` (GET /api/webrtc): the browser's session, then the
/// Opus decode, the jitter buffer and the clocked write. Idle when no WHIP session of the peer has audio now.
///
/// Why: `hop` gives it the status now. The words hold no RTT (Round-Trip Time) or loss: the transmitters announce a new SDP on each
/// change of the path, and these change all the time.
fn hop_in(status: &serde_json::Value, flow: &str) -> Option<wbs_plugin::path::Hop> {
    use wbs_plugin::path::Hop;
    let peer = flow.strip_prefix(crate::FLOW_PREFIX)?;
    let up = peer.to_uppercase();
    // The newest WHIP session of the peer: a reconnect makes a new one while the old one ends.
    let session = status["sessions"].as_array().and_then(|session_list| session_list.iter().filter(|session| session["kind"] == "whip" && session["flow"] == flow).max_by_key(|session| session["id"].as_u64().unwrap_or(0)));
    let Some(session) = session else {
        return Some(Hop::new().step(format!("WEB RTC IN {up}: no WHIP session now")).idle());
    };
    let id = session["id"].as_u64().unwrap_or(0);
    let hop = Hop::new()
        .origin(format!("WebRTC WHIP session {id} from peer {peer} (Opus 48 kHz stereo, SRTP over UDP)"))
        .step(format!("WEB RTC IN {up}: Opus decode (libopus, lost frames concealed by FEC and PLC)"))
        .step(format!("WEB RTC IN {up}: jitter buffer"))
        .step(format!("WEB RTC IN {up}: clocked write, 48 kHz stereo, 5 ms steps (stops after 60 ms without packets)"));
    Some(if session["connected"].as_bool().unwrap_or(false) && session["live"].as_bool().unwrap_or(false) { hop } else { hop.idle() })
}

/// Gives the `WEB RTC` parameters for the registry: webrtc/….
///
/// Why: IS-12, the API (Application Programming Interface) card and LOGIC read and write the TURN URL (Uniform Resource Locator) through this parameter.
pub fn params() -> Vec<wbs_plugin::params::Parameter> {
    use wbs_plugin::params::Parameter;
    vec![Parameter::text("webrtc", "webrtc/turn", "WEB RTC · TURN (empty = LAN only)").read("/api/webrtc", "/turn").write("/api/webrtc", r#"{"turn": $v}"#)]
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use wbs_plugin::path::Input;
    use wbs_plugin::Plugin;

    #[test]
    fn hop_of_a_live_whip_session() {
        let status = json!({"sessions": [
            {"id": 4, "kind": "whip", "name": "stn1", "flow": "wbs-webrtc-stn1", "connected": true, "live": false},
            {"id": 7, "kind": "whip", "name": "stn1", "flow": "wbs-webrtc-stn1", "connected": true, "live": true},
            {"id": 8, "kind": "whep", "name": "wbs-webrtc-stn1", "flow": "wbs-webrtc-stn1", "connected": true, "live": true},
        ]});
        let hop = super::hop_in(&status, "wbs-webrtc-stn1").unwrap();
        assert!(!hop.idle, "the newest session (7) is live");
        assert_eq!(hop.inputs, vec![Input::Origin("WebRTC WHIP session 7 from peer stn1 (Opus 48 kHz stereo, SRTP over UDP)".into())]);
        assert_eq!(hop.steps[0], "WEB RTC IN STN1: Opus decode (libopus, lost frames concealed by FEC and PLC)");
        assert_eq!(hop.steps.len(), 3);
        assert_eq!(hop.steps[2], "WEB RTC IN STN1: clocked write, 48 kHz stereo, 5 ms steps (stops after 60 ms without packets)");
    }

    #[test]
    fn hop_idle_without_a_session_and_none_for_other_flows() {
        let status = json!({"sessions": [{"id": 2, "kind": "whip", "name": "stn2", "flow": "wbs-webrtc-stn2", "connected": false, "live": false}]});
        let quiet = super::hop_in(&status, "wbs-webrtc-stn2").unwrap();
        assert!(quiet.idle && quiet.inputs.len() == 1, "a session that is not connected: the path stays, idle");
        let none = super::hop_in(&json!({"sessions": []}), "wbs-webrtc-stn9").unwrap();
        assert!(none.idle && none.inputs.is_empty());
        assert_eq!(none.steps, vec!["WEB RTC IN STN9: no WHIP session now"]);
        for other in ["wbs-faders-master", "wbs-webrtc-", "wbs-webrtc-BAD NAME", "wbs-codec-rx-1"] {
            assert!(super::hop(other).is_none(), "{other}");
        }
        assert!(super::hop("wbs-webrtc-stn9").is_some_and(|hop| hop.idle));
    }

    #[test]
    fn routes() {
        let plugin = super::WebRtcPlugin;
        assert!(plugin.get("/api/webrtc", "").is_some());
        assert!(plugin.get("/api/other", "").is_none());
        assert!(plugin.post("/api/other", "{}").is_none());
        // A bad peer name and a bad offer each answer 400, not 500.
        for path in ["/api/webrtc/whip/BAD NAME", "/api/webrtc/whip/stn1"] {
            match plugin.post(path, "not sdp") {
                Some(Ok(wbs_plugin::Reply::Json(400, _))) => {}
                _ => panic!("{path}: 400"),
            }
        }
        let reply = crate::post(&serde_json::from_str(r#"{"turn": "turn:turn.example:3478"}"#).unwrap()).unwrap();
        assert_eq!(reply["turn"], "turn:turn.example:3478");
        assert!(crate::post(&serde_json::from_str(r#"{"turn": "http://x"}"#).unwrap()).is_err());
        assert!(crate::post(&serde_json::from_str(r#"{"close": 999999}"#).unwrap()).is_err());
    }

    #[test]
    fn declares_itself() {
        wbs_plugin::shape::declare(&super::APP);
        let app = wbs_plugin::shape::app_of("wbs-webrtc-stn1").expect("wbs-webrtc-stn1 has its app");
        assert_eq!((app.name, app.domain), ("WEB RTC", wbs_plugin::shape::Domain::Moip));
    }
}
