// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! One WebRTC connection (str0m, sans-IO): the SDP answer, the UDP socket, and the thread that runs ICE, DTLS and
//! SRTP and gives the audio to its media (ingest.rs or egress.rs).
//!
//! Why a separate file: the connection is one job, apart from what the audio does. WHIP and WHEP use the same
//! loop. lib.rs calls `open` and `spawn`.

use crate::state;
use std::io::ErrorKind;
use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Once};
use std::time::{Duration, Instant};
use str0m::change::SdpOffer;
use str0m::media::{Direction, MediaData, Mid};
use str0m::net::{Protocol, Receive};
use str0m::{Candidate, Event, IceConnectionState, Input, Output, Rtc};

/// The longest wait for a packet before the media's tick.
///
/// Why: the flow writer of a WHIP session writes in 5 ms steps (ingest.rs), and a WHEP session sends a 20 ms Opus
/// frame as soon as the flow has it (egress.rs).
const TICK: Duration = Duration::from_millis(5);

/// The longest time from the answer to the connection. Why: a browser that never connects must not keep a thread.
const CONNECT_WITHIN: Duration = Duration::from_secs(15);

/// What a session does with its audio. Why: WHIP (ingest.rs) and WHEP (egress.rs) share the connection loop.
pub(crate) trait Media: Send {
    /// A media line of the session is ready (its mid and our direction). Why: WHEP writes to this mid.
    fn added(&mut self, _mid: Mid, _dir: Direction) {}
    /// One Opus frame came from the peer. Why: WHIP decodes it.
    fn data(&mut self, _d: &MediaData) {}
    /// Runs each loop (at least each 5 ms). Why: the paced flow writes, and the WHEP sends.
    fn tick(&mut self, _rtc: &mut Rtc, _now: Instant) {}
}

/// Installs the pure-Rust crypto of str0m one time. Why: str0m needs a process crypto provider before the first Rtc.
fn crypto() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| str0m::crypto::from_feature_flags().install_process_default());
}

/// Gives the address that the sessions use: the host's primary IPv4 (WBS_MXL_IP changes it).
///
/// Why: the browser must reach the address in the answer's candidate. The LAN address serves the same machine and
/// the LAN; TURN for off-site peers comes later (XTM.WBSps.ca#91 decision: LAN only first).
fn host_ip() -> IpAddr {
    wbs_net::wbs_host_ip().parse().unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST))
}

/// Makes a connection from a browser's SDP offer: a UDP socket on the host address, Opus only, and the SDP answer.
///
/// Why: WHIP and WHEP answer the offer in the POST's reply. The offer's direction gives ours (sendonly → we
/// receive; recvonly → we send).
pub(crate) fn open(offer: &str) -> Result<(Rtc, UdpSocket, String), String> {
    crypto();
    let offer = SdpOffer::from_sdp_string(offer).map_err(|e| format!("the SDP offer: {e}"))?;
    let socket = UdpSocket::bind((host_ip(), 0)).map_err(|e| format!("a UDP port: {e}"))?;
    let addr = socket.local_addr().map_err(|e| e.to_string())?;
    let mut rtc = Rtc::builder()
        .clear_codecs()
        .enable_opus(true, false)
        .set_stats_interval(Some(Duration::from_secs(1)))
        .build(Instant::now());
    let c = Candidate::host(addr, "udp").map_err(|e| format!("the host candidate: {e}"))?;
    rtc.add_local_candidate(c);
    let answer = rtc.sdp_api().accept_offer(offer).map_err(|e| format!("the SDP offer: {e}"))?;
    Ok((rtc, socket, answer.to_sdp_string()))
}

/// Starts the thread of session `id`. It ends when `stop` is set, when the peer goes, or when it does not connect.
///
/// Why: each session has its own socket and loop, so that one slow peer does not hold the others.
pub(crate) fn spawn(id: u64, rtc: Rtc, socket: UdpSocket, media: Box<dyn Media>, stop: Arc<AtomicBool>) {
    let r = std::thread::Builder::new().name(format!("webrtc-{id}")).spawn(move || {
        let why = run(id, rtc, &socket, media, &stop);
        wbs_log::info("webrtc", &format!("session {id} ended: {why}"));
        state::remove(id);
    });
    if r.is_err() {
        state::remove(id);
    }
}

/// Runs the connection until it ends, and gives the reason.
///
/// Why: str0m is sans-IO. This loop moves its packets to and from the socket, gives it the time, and gives the
/// events to the media and to the state.
pub(crate) fn run(id: u64, mut rtc: Rtc, socket: &UdpSocket, mut media: Box<dyn Media>, stop: &AtomicBool) -> String {
    let Ok(local) = socket.local_addr() else { return "no socket address".into() };
    let born = Instant::now();
    let mut connected = false;
    let mut buf = vec![0u8; 2000];
    loop {
        if stop.load(Ordering::Acquire) {
            rtc.disconnect();
            return "closed".into();
        }
        if !rtc.is_alive() {
            return "disconnected".into();
        }
        if !connected && born.elapsed() > CONNECT_WITHIN {
            return "no connection in 15 s".into();
        }
        media.tick(&mut rtc, Instant::now());
        // Send all that str0m has, give it the events, until it asks for the next time.
        let deadline = loop {
            match rtc.poll_output() {
                Ok(Output::Timeout(t)) => break t,
                Ok(Output::Transmit(t)) => {
                    let _ = socket.send_to(&t.contents, t.destination);
                }
                Ok(Output::Event(e)) => match e {
                    Event::Connected => {
                        connected = true;
                        state::with(id, |s| s.connected = true);
                    }
                    Event::IceConnectionStateChange(IceConnectionState::Disconnected) => return "the peer went".into(),
                    Event::MediaAdded(m) => media.added(m.mid, m.direction),
                    Event::MediaData(d) => media.data(&d),
                    Event::MediaIngressStats(s) => stats(id, s.rtt, s.loss),
                    Event::MediaEgressStats(s) => stats(id, s.rtt, s.loss),
                    _ => {}
                },
                Err(e) => {
                    state::with(id, |s| s.error = e.to_string());
                    return format!("error: {e}");
                }
            }
        };
        let now = Instant::now();
        let wait = deadline.saturating_duration_since(now).min(TICK);
        if wait.is_zero() {
            let _ = rtc.handle_input(Input::Timeout(now));
            continue;
        }
        let _ = socket.set_read_timeout(Some(wait));
        let input = match socket.recv_from(&mut buf) {
            Ok((n, source)) => match buf[..n].try_into() {
                Ok(contents) => Input::Receive(Instant::now(), Receive { proto: Protocol::Udp, source, destination: local, contents }),
                Err(_) => continue, // Not STUN, DTLS or RTP: ignore it.
            },
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => Input::Timeout(Instant::now()),
            Err(e) => return format!("socket: {e}"),
        };
        if let Err(e) = rtc.handle_input(input) {
            state::with(id, |s| s.error = e.to_string());
        }
    }
}

/// Keeps the RTT and the loss of the last stats event. Why: GET /api/webrtc gives them for each peer.
fn stats(id: u64, rtt: Option<Duration>, loss: Option<f32>) {
    state::with(id, |s| {
        if let Some(r) = rtt {
            s.rtt_ms = Some((r.as_secs_f64() * 10_000.0).round() / 10.0);
        }
        if loss.is_some() {
            s.loss = loss;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use str0m::media::MediaKind;

    /// A media that counts the Opus frames that come. Why: the end-to-end test below.
    struct Count(Arc<std::sync::atomic::AtomicU64>);
    impl Media for Count {
        fn data(&mut self, _d: &MediaData) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Makes a client Rtc with one Opus line in `dir` and its offer. Why: the tests play the browser.
    fn client(dir: Direction) -> (Rtc, str0m::change::SdpPendingOffer, String, Mid) {
        crypto();
        let mut rtc = Rtc::builder().clear_codecs().enable_opus(true, false).build(Instant::now());
        let mut api = rtc.sdp_api();
        let mid = api.add_media(MediaKind::Audio, dir, None, None, None);
        let (offer, pending) = api.apply().expect("an offer");
        (rtc, pending, offer.to_sdp_string(), mid)
    }

    #[test]
    fn whip_offer_gets_a_receive_answer_with_opus() {
        let (mut c, pending, offer, _) = client(Direction::SendOnly);
        let (_rtc, _sock, answer) = open(&offer).expect("the answer");
        assert!(answer.contains("opus/48000/2"), "{answer}");
        assert!(answer.contains("a=recvonly"), "{answer}");
        assert!(answer.contains("typ host"), "a host candidate: {answer}");
        let a = str0m::change::SdpAnswer::from_sdp_string(&answer).expect("parse");
        c.sdp_api().accept_answer(pending, a).expect("the client takes the answer");
    }

    #[test]
    fn whep_offer_gets_a_send_answer() {
        let (_c, _p, offer, _) = client(Direction::RecvOnly);
        let (_rtc, _sock, answer) = open(&offer).expect("the answer");
        assert!(answer.contains("a=sendonly"), "{answer}");
    }

    #[test]
    fn a_bad_offer_is_refused() {
        assert!(open("not sdp").is_err());
    }

    /// The whole path on this machine: ICE, DTLS, SRTP, and Opus frames from the client into a session's media.
    #[test]
    fn frames_come_through_end_to_end() {
        let (mut c, pending, offer, mid) = client(Direction::SendOnly);
        let (rtc, sock, answer) = open(&offer).expect("the answer");
        let got = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let (g2, s2) = (got.clone(), stop.clone());
        let server = std::thread::spawn(move || run(0, rtc, &sock, Box::new(Count(g2)), &s2));
        let a = str0m::change::SdpAnswer::from_sdp_string(&answer).expect("parse");
        c.sdp_api().accept_answer(pending, a).expect("accept");
        let cs = UdpSocket::bind((host_ip(), 0)).expect("client socket");
        let caddr = cs.local_addr().unwrap();
        c.add_local_candidate(Candidate::host(caddr, "udp").unwrap());
        let mut enc = opus_codec::Encoder::new(opus_codec::SampleRate::Hz48000, opus_codec::Channels::Stereo, opus_codec::Application::Audio).unwrap();
        let pcm = vec![0.1f32; 960 * 2];
        let mut pkt = vec![0u8; 1500];
        let (mut sent, mut rtp, mut buf) = (0u64, 0u64, vec![0u8; 2000]);
        let t0 = Instant::now();
        let mut next_send = Instant::now();
        while t0.elapsed() < Duration::from_secs(8) && got.load(Ordering::Relaxed) < 10 {
            if c.is_connected() && Instant::now() >= next_send {
                next_send += Duration::from_millis(20);
                let n = enc.encode_float(&pcm, &mut pkt).unwrap();
                let w = c.writer(mid).expect("writer");
                let pt = w.payload_params().next().expect("opus").pt();
                w.write(pt, Instant::now(), str0m::media::MediaTime::new(rtp, str0m::media::Frequency::FORTY_EIGHT_KHZ), pkt[..n].to_vec()).unwrap();
                rtp += 960;
                sent += 1;
            }
            let deadline = loop {
                match c.poll_output().unwrap() {
                    Output::Timeout(t) => break t,
                    Output::Transmit(t) => {
                        cs.send_to(&t.contents, t.destination).unwrap();
                    }
                    Output::Event(_) => {}
                }
            };
            let wait = deadline.saturating_duration_since(Instant::now()).clamp(Duration::from_millis(1), Duration::from_millis(5));
            cs.set_read_timeout(Some(wait)).unwrap();
            let input = match cs.recv_from(&mut buf) {
                Ok((n, source)) => Input::Receive(Instant::now(), Receive { proto: Protocol::Udp, source, destination: caddr, contents: buf[..n].try_into().unwrap() }),
                Err(_) => Input::Timeout(Instant::now()),
            };
            c.handle_input(input).unwrap();
        }
        stop.store(true, Ordering::Release);
        assert_eq!(server.join().unwrap(), "closed");
        assert!(got.load(Ordering::Relaxed) >= 10, "{} of {sent} frames came through", got.load(Ordering::Relaxed));
    }

    /// A real browser as the WHIP peer: headless Chrome sends an oscillator as Opus to a session on this machine.
    /// Run by hand (it starts Chrome): `cargo test -p wbs-webrtc -- --ignored chrome`.
    #[test]
    #[ignore]
    fn chrome_whip_interop() {
        use std::io::{BufRead, BufReader, Read, Write};
        let page = r#"<!doctype html><script>
          (async () => {
            const ac = new AudioContext(); const o = ac.createOscillator(); const d = ac.createMediaStreamDestination();
            o.connect(d); o.start();
            const pc = new RTCPeerConnection();
            pc.addTransceiver(d.stream.getAudioTracks()[0], { direction: 'sendonly' });
            await pc.setLocalDescription(await pc.createOffer());
            const r = await fetch('/whip', { method: 'POST', headers: { 'Content-Type': 'application/sdp' }, body: pc.localDescription.sdp });
            await pc.setRemoteDescription({ type: 'answer', sdp: await r.text() });
          })();
        </script>"#;
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let got = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let (g2, s2) = (got.clone(), stop.clone());
        std::thread::spawn(move || {
            // Chrome opens spare connections that send nothing: each is answered on its own thread.
            for c in l.incoming().flatten() {
                let (g2, s2) = (g2.clone(), s2.clone());
                std::thread::spawn(move || {
                let mut r = BufReader::new(c.try_clone().unwrap());
                let mut first = String::new();
                r.read_line(&mut first).unwrap();
                let mut len = 0usize;
                loop {
                    let mut h = String::new();
                    r.read_line(&mut h).unwrap();
                    if h.trim().is_empty() { break; }
                    if let Some(v) = h.to_ascii_lowercase().strip_prefix("content-length:") { len = v.trim().parse().unwrap(); }
                }
                if first.trim().is_empty() { return; }
                let mut body = vec![0u8; len];
                r.read_exact(&mut body).unwrap();
                let (ct, out) = if first.starts_with("POST /whip") {
                    let (rtc, sock, answer) = open(&String::from_utf8(body).unwrap()).expect("answer");
                    let (g, s) = (g2.clone(), s2.clone());
                    std::thread::spawn(move || run(0, rtc, &sock, Box::new(Count(g)), &s));
                    ("application/sdp", answer)
                } else {
                    ("text/html", page.to_string())
                };
                let mut c = c;
                let _ = write!(c, "HTTP/1.1 201 OK\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{out}", out.len());
                });
            }
        });
        let prof = std::env::temp_dir().join(format!("wbs-webrtc-chrome-{port}"));
        let mut chrome = std::process::Command::new("google-chrome")
            .args(["--headless=new", "--no-sandbox", "--no-first-run", "--autoplay-policy=no-user-gesture-required"])
            .arg(format!("--user-data-dir={}", prof.display()))
            .arg(format!("http://127.0.0.1:{port}/"))
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("google-chrome");
        let t0 = Instant::now();
        while t0.elapsed() < Duration::from_secs(20) && got.load(Ordering::Relaxed) < 50 {
            std::thread::sleep(Duration::from_millis(100));
        }
        let _ = chrome.kill();
        let _ = chrome.wait();
        stop.store(true, Ordering::Release);
        let _ = std::fs::remove_dir_all(prof);
        let n = got.load(Ordering::Relaxed);
        eprintln!("chrome: {n} Opus frames in {:.1} s", t0.elapsed().as_secs_f64());
        assert!(n >= 50, "{n} frames from Chrome");
    }
}
