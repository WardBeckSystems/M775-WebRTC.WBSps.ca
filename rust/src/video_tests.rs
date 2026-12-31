// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The video contributor against one stand-in for MediaMTX and the gateway, on the loopback: what is asked of each,
//! the answer given back, the state shown and the release on CLOSE. The shapes of the gateway's replies are those of
//! mxl-srt-gateway 1.5.6.

use super::*;
use std::io::{BufRead, BufReader, Read, Write};

const OFFER: &str = "v=0\r\nm=video 9 UDP/TLS/RTP/SAVPF 102\r\na=rtpmap:102 H264/90000\r\n";

/// A stand-in that answers both programs and notes each request ("METHOD path body").
fn stand_in() -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("127.0.0.1:{}", listener.local_addr().unwrap().port());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let noted = seen.clone();
    std::thread::spawn(move || {
        for connection in listener.incoming().flatten() {
            let mut reader = BufReader::new(connection.try_clone().unwrap());
            let mut first = String::new();
            reader.read_line(&mut first).unwrap();
            let mut content_length = 0usize;
            loop {
                let mut header = String::new();
                reader.read_line(&mut header).unwrap();
                if header.trim().is_empty() {
                    break;
                }
                if let Some(value) = header.to_ascii_lowercase().strip_prefix("content-length:") {
                    content_length = value.trim().parse().unwrap();
                }
            }
            let mut body = vec![0u8; content_length];
            reader.read_exact(&mut body).unwrap();
            let words: Vec<&str> = first.split_whitespace().collect();
            let (method, path) = (words[0], words[1]);
            lock(&noted).push(format!("{method} {path} {}", String::from_utf8_lossy(&body)));
            let (status, extra, reply) = if path.ends_with("/whip") {
                ("201 Created", format!("Location: {path}/session-one\r\n"), "v=0\r\nanswer\r\n".to_string())
            } else if path.ends_with("/status") {
                ("200 OK", String::new(), json!({"state": "running", "error": "", "srt": {"connected": true}, "flows": {"video": "video-flow", "audio": ["audio-flow"]}}).to_string())
            } else if method == "GET" {
                ("404 Not Found", String::new(), String::new())
            } else {
                ("200 OK", String::new(), "{}".to_string())
            };
            let mut connection = connection;
            let _ = write!(connection, "HTTP/1.1 {status}\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{reply}", reply.len());
        }
    });
    (address, seen)
}

fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(10), "no {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn a_video_contributor_is_made_shown_and_released() {
    let folder = std::env::temp_dir().join(format!("wbs-webrtc-video-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    std::env::set_var("WBS_LOG_FILE", folder.join("tap.log"));
    assert_eq!(start("guest", "not an offer").unwrap_err().0, 400);
    assert_eq!(start("guest", "v=0\r\nm=video 9 RTP 96\r\na=rtpmap:96 VP8/90000\r\n").unwrap_err().0, 400);
    assert_eq!(start("guest", OFFER).unwrap_err().0, 409, "no default addresses");
    let (address, seen) = stand_in();
    assert!(set(&json!({"gateway": "ftp://x"})).is_err());
    set(&json!({"mediamtx": format!("http://{address}/"), "mediamtx_srt": "mediamtx.example:8890", "gateway": format!("http://{address}")})).unwrap();
    let (id, answer) = start("guest", OFFER).unwrap();
    assert!(answer.contains("answer"));
    let session = || crate::status()["sessions"].as_array().unwrap().iter().find(|session| session["id"] == id).cloned();
    wait_for("a live picture", || session().is_some_and(|session| session["live"] == true));
    let shown = session().unwrap();
    assert_eq!((shown["kind"].as_str(), shown["video_flow"].as_str(), shown["flow"].as_str()), (Some("video"), Some("video-flow"), Some("audio-flow")));
    assert!(crate::devices().iter().any(|device| device.writes == ["video-flow", "audio-flow"]));
    let asked = lock(&seen).join("\n");
    assert!(asked.contains("POST /api/v1/channels ") && asked.contains("\"streamid\":\"read:wbs-guest\"") && asked.contains("\"remote_host\":\"mediamtx.example\""), "{asked}");
    assert!(asked.contains("POST /wbs-guest/whip v=0"), "{asked}");
    assert!(state::close(id));
    wait_for("the release", || session().is_none());
    let asked = lock(&seen).join("\n");
    assert!(asked.contains("DELETE /wbs-guest/whip/session-one") && asked.contains("DELETE /api/v1/channels/wbs-guest "), "{asked}");
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_picture_is_live_only_while_running_and_connected() {
    let look = look_of(&json!({"state": "connecting", "error": "no stream", "srt": {"connected": false}, "flows": {"video": "v", "audio": ["a"]}}));
    assert_eq!(look, Look { live: false, video_flow: "v".into(), audio_flow: "a".into(), error: "no stream".into() });
}

/// The end of a session goes to the configured MediaMTX, whatever host its answer names.
#[test]
fn a_session_is_always_on_the_configured_host() {
    let configured = "http://127.0.0.1:8889";
    let wanted = "http://127.0.0.1:8889/wbs-guest/whip/session-one";
    for location in ["/wbs-guest/whip/session-one", "http://other.example/wbs-guest/whip/session-one", "https://127.0.0.1:1/wbs-guest/whip/session-one"] {
        assert_eq!(resource_of(configured, location), wanted, "{location}");
    }
    assert_eq!(resource_of(configured, "@other.example/session"), "http://127.0.0.1:8889/@other.example/session");
    assert_eq!(resource_of(configured, ""), "");
}
