// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! WHEP out: an MXL flow, encoded to Opus (48 kHz stereo, 20 ms frames, 128 kb/s, in-band FEC) and sent to the peer.
//!
//! Why a separate file: the send side of a session is one job, apart from the connection (session.rs) and the
//! receive side (ingest.rs). lib.rs makes an `Egress` for each WHEP session.

use crate::session::Media;
use crate::state;
use opus_codec::{Application, Bitrate, Channels, Encoder, SampleRate};
use std::time::{Duration, Instant};
use str0m::format::Codec;
use str0m::media::{Direction, Frequency, MediaTime, Mid};
use str0m::Rtc;
use wbs_rackio::{peaks, Reader, MAX_BLOCK};

/// One Opus frame: 20 ms at 48 kHz. Why: the frame size that all browsers take.
const FRAME: usize = 960;
/// The bit rate. Why: the turret return decision (XTM.WBSps.ca#91): one stereo track at 128 kb/s.
const BITRATE: i32 = 128_000;

/// Gives two channels from a flow's block: a mono flow goes to both, a wider flow gives its first two.
///
/// Why: the Opus track is stereo; the flows of the Tap are 1 … 64 channels.
pub(crate) fn stereo(block: &[Vec<f32>]) -> [Vec<f32>; 2] {
    match block {
        [] => [Vec::new(), Vec::new()],
        [m] => [m.clone(), m.clone()],
        [l, r, ..] => [l.clone(), r.clone()],
    }
}

/// The WHEP media of one session: the flow's reader, the Opus encoder and the RTP time.
///
/// Why: session.rs gives it a tick each 5 ms; each tick sends the whole frames that the flow has.
pub(crate) struct Egress {
    id: u64,
    src: String,
    reader: Option<Reader>,
    cursor: usize,
    tries: Instant,
    enc: Option<Encoder>,
    mid: Option<Mid>,
    /// Interleaved stereo samples not yet sent (less than one frame after each tick).
    acc: Vec<f32>,
    rtp: u64,
    pkt: Vec<u8>,
    peak: Vec<f32>,
}

impl Egress {
    /// Makes the media of WHEP session `id`, which sends flow `src`. Why: lib.rs calls it for each WHEP offer.
    pub(crate) fn new(id: u64, src: &str) -> Self {
        let enc = Encoder::new(SampleRate::Hz48000, Channels::Stereo, Application::Audio)
            .and_then(|mut e| {
                e.set_bitrate(Bitrate::Custom(BITRATE))?;
                e.set_inband_fec(true)?;
                e.set_packet_loss_perc(10)?;
                Ok(e)
            })
            .map_err(|err| state::with(id, |s| s.error = format!("the Opus encoder: {err}")))
            .ok();
        wbs_log::info("webrtc", &format!("WHEP session {id}: {src} out"));
        Egress {
            id,
            src: src.to_string(),
            reader: None,
            cursor: 0,
            tries: Instant::now() - Duration::from_secs(10),
            enc,
            mid: None,
            acc: Vec::new(),
            rtp: 0,
            pkt: vec![0u8; 1500],
            peak: Vec::new(),
        }
    }

    /// Opens the flow (once a second until it exists). Why: a WHEP player can connect before its flow is written.
    fn open(&mut self) {
        if self.reader.is_some() || self.tries.elapsed() < Duration::from_secs(1) {
            return;
        }
        self.tries = Instant::now();
        match Reader::open(&self.src) {
            Some(r) if r.rate() == 48_000 => {
                self.cursor = r.head().unwrap_or(0);
                state::with(self.id, |s| s.error.clear());
                self.reader = Some(r);
            }
            Some(r) => state::with(self.id, |s| s.error = format!("{}: {} Hz (48 kHz only)", self.src, r.rate())),
            None => state::with(self.id, |s| s.error = format!("{} not found", self.src)),
        }
    }

    /// Reads the flow's new samples into `acc`. Why: the frames are cut from `acc` in 20 ms steps.
    fn read(&mut self) {
        let Some(r) = &self.reader else { return };
        let Some(head) = r.head() else {
            self.reader = None;
            return;
        };
        let len = r.len().max(1);
        let mut a = (head + len - self.cursor) % len;
        // Behind by more than one block: skip to the newest block, not a burst.
        if a > MAX_BLOCK {
            self.cursor = (head + len - MAX_BLOCK) % len;
            a = MAX_BLOCK;
        }
        if a == 0 {
            return;
        }
        let [l, rr] = stereo(&r.read(self.cursor, a));
        self.cursor = (self.cursor + a) % len;
        peaks(&[l.clone(), rr.clone()], &mut self.peak);
        for (x, y) in l.iter().zip(&rr) {
            self.acc.extend([*x, *y]);
        }
    }
}

impl Media for Egress {
    fn added(&mut self, mid: Mid, dir: Direction) {
        if matches!(dir, Direction::SendOnly | Direction::SendRecv) {
            self.mid = Some(mid);
        }
    }

    fn tick(&mut self, rtc: &mut Rtc, now: Instant) {
        self.open();
        self.read();
        // Not connected, or nothing to send to: the samples are dropped, so that the first frame is fresh.
        let (Some(mid), Some(enc)) = (self.mid, self.enc.as_mut()) else {
            self.acc.clear();
            return;
        };
        if !rtc.is_connected() || wbs_common::profile::refuse_transmit().is_some() {
            self.acc.clear();
            return;
        }
        let mut sent = 0u64;
        while self.acc.len() >= FRAME * 2 {
            let Ok(n) = enc.encode_float(&self.acc[..FRAME * 2], &mut self.pkt) else { break };
            self.acc.drain(..FRAME * 2);
            let Some(w) = rtc.writer(mid) else { break };
            let Some(pt) = w.payload_params().find(|p| p.spec().codec == Codec::Opus).map(|p| p.pt()) else { break };
            if w.write(pt, now, MediaTime::new(self.rtp, Frequency::FORTY_EIGHT_KHZ), self.pkt[..n].to_vec()).is_err() {
                break;
            }
            self.rtp += FRAME as u64;
            sent += 1;
        }
        if sent > 0 {
            let peak = self.peak.clone();
            state::with(self.id, |s| {
                s.packets += sent;
                s.last_packet = Some(now);
                s.peak = peak;
                s.buffer_ms = 0;
            });
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn two_channels_from_any_width() {
        assert_eq!(super::stereo(&[vec![1.0]]), [vec![1.0], vec![1.0]], "mono to both");
        assert_eq!(super::stereo(&[vec![1.0], vec![2.0], vec![3.0]]), [vec![1.0], vec![2.0]], "the first two");
        assert_eq!(super::stereo(&[]), [Vec::<f32>::new(), Vec::new()]);
    }
}
