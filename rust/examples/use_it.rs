// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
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
