// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The plugin that connects WEB RTC to the Tap host: the routes /api/webrtc, /api/webrtc/whip/<peer>,
//! /api/webrtc/whep/<flow>, the devices and the parameters.
//!
//! Why a separate file: the host contract (wbs_plugin::Plugin) is one job, apart from the sessions. Used by lib.rs
//! (plug() is re-exported) and by the Tap host, which calls plug().

use wbs_plugin::reply::loads_obj;
use wbs_plugin::{json_reply, Plugin, RouteResult};

/// The WEB RTC plugin. Why: the host calls its methods for each request and at the start.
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
            return Some(loads_obj(body).and_then(|d| crate::post(&d)).map(|v| json_reply(&v)));
        }
        if let Some(peer) = path.strip_prefix("/api/webrtc/whip/") {
            return Some(crate::whip(peer, body));
        }
        path.strip_prefix("/api/webrtc/whep/").map(|flow| crate::whep(flow, body))
    }
}

/// Registers the WEB RTC plugin and declares its parameters.
///
/// Why: the Tap host calls it once at the start. Without it, /api/webrtc and the parameters do not exist.
pub fn plug() {
    wbs_plugin::register(&WebRtcPlugin);
    wbs_plugin::params::declare(params());
}

/// Gives the WEB RTC parameters for the registry: webrtc/….
///
/// Why: IS-12, the API card and LOGIC read and write the TURN URL through this parameter.
pub fn params() -> Vec<wbs_plugin::params::Param> {
    use wbs_plugin::params::Param;
    vec![Param::text("webrtc", "webrtc/turn", "WEB RTC · TURN (empty = LAN only)").read("/api/webrtc", "/turn").write("/api/webrtc", r#"{"turn": $v}"#)]
}

#[cfg(test)]
mod tests {
    use wbs_plugin::Plugin;

    #[test]
    fn routes() {
        let p = super::WebRtcPlugin;
        assert!(p.get("/api/webrtc", "").is_some());
        assert!(p.get("/api/other", "").is_none());
        assert!(p.post("/api/other", "{}").is_none());
        // A bad peer name and a bad offer each answer 400, not 500.
        for path in ["/api/webrtc/whip/BAD NAME", "/api/webrtc/whip/stn1"] {
            match p.post(path, "not sdp") {
                Some(Ok(wbs_plugin::Reply::Json(400, _))) => {}
                _ => panic!("{path}: 400"),
            }
        }
        let v = crate::post(&serde_json::from_str(r#"{"turn": "turn:turn.example:3478"}"#).unwrap()).unwrap();
        assert_eq!(v["turn"], "turn:turn.example:3478");
        assert!(crate::post(&serde_json::from_str(r#"{"turn": "http://x"}"#).unwrap()).is_err());
        assert!(crate::post(&serde_json::from_str(r#"{"close": 999999}"#).unwrap()).is_err());
    }
}
