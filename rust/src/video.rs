// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! Picture and sound from a browser (XTM.WBSps.ca#276), by two outside programs: MediaMTX takes the browser's WHIP
//! (WebRTC-HTTP Ingestion Protocol) and serves it over SRT (Secure Reliable Transport); mxl-srt-gateway calls it and
//! writes MXL (Media eXchange Layer) video and audio flows. None of their code is linked.
//!
//! What this file does: `POST /api/webrtc/video/whip/<peer>` makes the gateway's channel `wbs-<peer>`, passes the
//! browser's offer to MediaMTX and gives its answer back, so the media goes from the browser to MediaMTX directly.
//! A watcher thread for each contributor reads the gateway's state, and releases the channel and the MediaMTX session
//! on CLOSE, or when no picture came for some seconds (the browser went).
//!
//! Alignment: MediaMTX stamps picture and sound of one browser on one clock in the transport stream, and the gateway
//! keeps them by those times.
//!
//! The browser must offer H.264: the transport stream between the two programs does not carry VP8.
//! There is no default address: a video contributor is refused until the three addresses are set.

use crate::state;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use wbs_rackio::lock;

/// The longest one call to an outside program takes.
const CALL_TIMEOUT: Duration = Duration::from_secs(5);
/// The time between two looks at the gateway.
const WATCH_STEP: Duration = Duration::from_millis(500);
/// A contributor that was live and gives no picture for this long went: its flows are released.
const GONE_AFTER: Duration = Duration::from_secs(8);
/// A contributor that never became live is released after this long.
const NEVER_CAME_AFTER: Duration = Duration::from_secs(40);
/// The settings file beside the Tap's log.
const SETTINGS_FILE: &str = "webrtc-video.json";

/// The two programs and the picture that the gateway writes.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Settings {
    /// MediaMTX's WHIP address: `http://host:8889`
    pub(crate) mediamtx: String,
    /// MediaMTX's SRT address as the gateway reaches it: `host:8890`
    pub(crate) mediamtx_srt: String,
    /// mxl-srt-gateway's REST (Representational State Transfer) address: `http://host:8120`
    pub(crate) gateway: String,
    pub(crate) width: u64,
    pub(crate) height: u64,
    pub(crate) rate: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { mediamtx: String::new(), mediamtx_srt: String::new(), gateway: String::new(), width: 1280, height: 720, rate: "30".into() }
    }
}

impl Settings {
    /// Applies the keys of `{"video": {…}}`; an error changes nothing.
    fn apply(&mut self, body: &Value) -> Result<(), String> {
        let body = body.as_object().ok_or("video: an object")?;
        let mut next = self.clone();
        for (key, value) in body {
            let text = || value.as_str().map(|text| text.trim().trim_end_matches('/').to_string()).ok_or_else(|| format!("video.{key}: a text"));
            match key.as_str() {
                "mediamtx" | "gateway" => {
                    let address = text()?;
                    if !(address.is_empty() || address.starts_with("http://")) {
                        return Err(format!("video.{key}: http://host:port, or empty"));
                    }
                    if key == "mediamtx" { next.mediamtx = address } else { next.gateway = address }
                }
                "mediamtx_srt" => {
                    let address = text()?;
                    if !(address.is_empty() || host_and_port(&address).is_some()) {
                        return Err("video.mediamtx_srt: host:port, or empty".into());
                    }
                    next.mediamtx_srt = address;
                }
                "width" | "height" => {
                    let number = value.as_u64().filter(|number| (128..=4096).contains(number) && number % 2 == 0).ok_or_else(|| format!("video.{key}: an even number, 128 … 4096"))?;
                    if key == "width" { next.width = number } else { next.height = number }
                }
                "rate" => {
                    let rate = text()?;
                    if !["24", "25", "30000/1001", "30", "50", "60000/1001", "60"].contains(&rate.as_str()) {
                        return Err("video.rate: 24, 25, 30000/1001, 30, 50, 60000/1001 or 60".into());
                    }
                    next.rate = rate;
                }
                _ => return Err(format!("video.{key}: no such setting")),
            }
        }
        *self = next;
        Ok(())
    }

    fn json(&self) -> Value {
        json!({"mediamtx": self.mediamtx, "mediamtx_srt": self.mediamtx_srt, "gateway": self.gateway, "width": self.width, "height": self.height, "rate": self.rate})
    }

    fn ready(&self) -> bool {
        !self.mediamtx.is_empty() && !self.mediamtx_srt.is_empty() && !self.gateway.is_empty()
    }
}

fn host_and_port(address: &str) -> Option<(&str, u16)> {
    let (host, port) = address.rsplit_once(':')?;
    let port = port.parse().ok().filter(|port| *port > 0)?;
    (!host.is_empty() && !host.contains('/')).then_some((host, port))
}

fn stored() -> &'static Mutex<Option<Settings>> {
    static SETTINGS: Mutex<Option<Settings>> = Mutex::new(None);
    &SETTINGS
}

fn settings_path() -> std::path::PathBuf {
    wbs_log::log_path().with_file_name(SETTINGS_FILE)
}

/// The settings in force: the kept file is read the first time.
pub(crate) fn settings() -> Settings {
    lock(stored())
        .get_or_insert_with(|| {
            let mut settings = Settings::default();
            if let Some(kept) = std::fs::read_to_string(settings_path()).ok().and_then(|text| serde_json::from_str::<Value>(&text).ok()) {
                let _ = settings.apply(&kept);
            }
            settings
        })
        .clone()
}

/// `{"video": {…}}` of POST /api/webrtc.
pub(crate) fn set(body: &Value) -> Result<(), String> {
    let mut next = settings();
    next.apply(body)?;
    if let Err(write_error) = std::fs::write(settings_path(), next.json().to_string()) {
        wbs_log::information("webrtc", &format!("video settings not kept: {write_error}"));
    }
    *lock(stored()) = Some(next);
    Ok(())
}

/// The settings as GET /api/webrtc gives them.
pub(crate) fn settings_json() -> Value {
    let settings = settings();
    let mut reply = settings.json();
    reply["ready"] = json!(settings.ready());
    reply
}

/// The name of a contributor's gateway channel and MediaMTX path.
pub(crate) fn channel_name(peer: &str) -> String {
    format!("wbs-{peer}")
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new().timeout(CALL_TIMEOUT).redirects(0).build()
}

/// The text of a failed call, with what the other side said.
fn said(what: &str, error: ureq::Error) -> String {
    match error {
        ureq::Error::Status(code, response) => format!("{what}: {code} {}", response.into_string().unwrap_or_default().chars().take(200).collect::<String>()),
        ureq::Error::Transport(transport) => format!("{what}: {transport}"),
    }
}

/// Makes (or sets again) the gateway's channel that calls MediaMTX for this contributor.
fn make_channel(settings: &Settings, name: &str) -> Result<(), String> {
    let (host, port) = host_and_port(&settings.mediamtx_srt).ok_or("video.mediamtx_srt: host:port")?;
    let document = json!({
        "id": name, "label": name, "direction": "ingest", "enabled": true,
        "srt": {"mode": "caller", "remote_host": host, "remote_port": port, "latency_ms": 120, "streamid": format!("read:{name}")},
        "target": {"width": settings.width, "height": settings.height, "scan": "progressive", "rate": settings.rate},
    });
    let channels = format!("{}/api/v1/channels", settings.gateway);
    let one = format!("{channels}/{name}");
    let (method, address) = if agent().get(&one).call().is_ok() { ("PUT", one) } else { ("POST", channels) };
    agent().request(method, &address).set("Content-Type", "application/json").send_string(&document.to_string()).map(drop).map_err(|error| said("the gateway", error))
}

/// Gives the address of a session from its `Location`: always on the configured MediaMTX, whatever host it names.
///
/// Why: the Tap sends a DELETE there at the end of the session, and an answer must not send that to another host.
fn resource_of(mediamtx: &str, location: &str) -> String {
    let path = match location.split_once("://") {
        Some((_, rest)) => rest.find('/').map_or("", |start| &rest[start..]),
        None => location,
    };
    if path.is_empty() {
        return String::new();
    }
    format!("{mediamtx}/{}", path.trim_start_matches('/'))
}

/// Gives the offer to MediaMTX: the answer and the address of the new session (for its end).
fn offer_to_mediamtx(settings: &Settings, name: &str, offer: &str) -> Result<(String, String), String> {
    let address = format!("{}/{name}/whip", settings.mediamtx);
    let response = agent().post(&address).set("Content-Type", "application/sdp").send_string(offer).map_err(|error| said("MediaMTX", error))?;
    if response.status() != 201 {
        return Err(format!("MediaMTX: {} instead of 201", response.status()));
    }
    let resource = resource_of(&settings.mediamtx, response.header("Location").unwrap_or_default());
    Ok((response.into_string().map_err(|error| format!("MediaMTX: {error}"))?, resource))
}

/// Releases a contributor's session at MediaMTX and, unless a newer session of the peer has it, the gateway's channel.
fn release(settings: &Settings, name: &str, resource: &str, keep_channel: bool) {
    if !resource.is_empty() {
        if let Err(error) = agent().delete(resource).call() {
            wbs_log::information("webrtc", &said("the end of the MediaMTX session", error));
        }
    }
    if !keep_channel {
        if let Err(error) = agent().delete(&format!("{}/api/v1/channels/{name}", settings.gateway)).call() {
            wbs_log::information("webrtc", &said("the end of the gateway channel", error));
        }
    }
}

/// What the gateway says of a channel: is the picture running, its flows and the reason when not.
#[derive(Debug, PartialEq)]
pub(crate) struct Look {
    pub(crate) live: bool,
    pub(crate) video_flow: String,
    pub(crate) audio_flow: String,
    pub(crate) error: String,
}

pub(crate) fn look_of(status: &Value) -> Look {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
    let live = status["state"] == "running" && status["srt"]["connected"] == true;
    Look {
        live,
        video_flow: text(&status["flows"]["video"]),
        audio_flow: text(&status["flows"]["audio"][0]),
        error: if live { String::new() } else { text(&status["error"]) },
    }
}

/// The watcher of one contributor, until CLOSE or until the browser went.
fn watch(id: u64, peer: String, settings: Settings, resource: String, stop: Arc<AtomicBool>) {
    let name = channel_name(&peer);
    let started = Instant::now();
    let mut last_live: Option<Instant> = None;
    while !stop.load(Ordering::Acquire) {
        std::thread::sleep(WATCH_STEP);
        let status = agent().get(&format!("{}/api/v1/channels/{name}/status", settings.gateway)).call().ok().and_then(|response| response.into_string().ok()).and_then(|text| serde_json::from_str::<Value>(&text).ok());
        let look = status.as_ref().map(look_of);
        let now = Instant::now();
        if look.as_ref().is_some_and(|look| look.live) {
            last_live = Some(now);
        }
        state::with(id, |session| match look {
            Some(look) => {
                session.connected = last_live.is_some();
                session.last_packet = look.live.then_some(now);
                session.video_flow = look.video_flow;
                session.audio_flow = look.audio_flow;
                session.error = look.error;
            }
            None => session.error = "the gateway does not answer".into(),
        });
        if last_live.map_or(started.elapsed() > NEVER_CAME_AFTER, |live| live.elapsed() > GONE_AFTER) {
            break;
        }
    }
    release(&settings, &name, &resource, state::newer_video(&peer, id));
    state::remove(id);
}

/// Answers `POST /api/webrtc/video/whip/<peer>`. Ok: the session's id and MediaMTX's answer. The error has its
/// HTTP (HyperText Transfer Protocol) status.
pub(crate) fn start(peer: &str, offer: &str) -> Result<(u64, String), (u16, String)> {
    if !offer.starts_with("v=0") {
        return Err((400, "the body: the SDP (Session Description Protocol) offer".into()));
    }
    if !offer.to_ascii_uppercase().contains("H264/90000") {
        return Err((400, "the offer has no H.264 video (the browser must prefer it)".into()));
    }
    let settings = settings();
    if !settings.ready() {
        return Err((409, "set video.mediamtx, video.mediamtx_srt and video.gateway first".into()));
    }
    let name = channel_name(peer);
    // in the list before the channel is made, so that the old session of the peer leaves the channel
    let (id, stop) = state::add(state::Kind::Video, peer);
    let made = make_channel(&settings, &name).and_then(|()| offer_to_mediamtx(&settings, &name, offer));
    match made {
        Ok((answer, resource)) => {
            let peer = peer.to_string();
            std::thread::Builder::new().name(format!("webrtc-video-{id}")).spawn(move || watch(id, peer, settings, resource, stop)).ok();
            Ok((id, answer))
        }
        Err(error) => {
            release(&settings, &name, "", state::newer_video(peer, id));
            state::remove(id);
            Err((502, error))
        }
    }
}

#[cfg(test)]
#[path = "video_tests.rs"]
mod tests;
