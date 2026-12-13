// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! WHIP in: a peer's Opus audio, decoded (lost frames concealed) and written on the clock into the MXL flow
//! `wbs-webrtc-<peer>` (48 kHz, 2 channels).
//!
//! Why a separate file: the receive side of a session is one job, apart from the connection (session.rs) and the
//! send side (egress.rs). lib.rs makes an `Ingest` for each WHIP session.
//!
//! The flow is the backup leg of the COMS A/B select (COMS.WBSps.ca failover.rs): the select reads the age of its
//! write head. So the writer stops when no packet came for 60 ms: the head ages and the select does not take a
//! dead backup. It does not write silence for a peer that went.

use crate::fifo::Fifo;
use crate::session::Media;
use crate::state;
use opus_codec::{Channels, Decoder, SampleRate};
use std::sync::Arc;
use std::time::{Duration, Instant};
use str0m::format::Codec;
use str0m::media::MediaData;
use str0m::Rtc;
use wbs_mxl::{engine, media_now, ClockedWriter, MxlFlow};
use wbs_rackio::{peaks_f64, MAX_BLOCK, RING_S};

/// The rate of the flow and of Opus. Why: Opus in WebRTC is always 48 kHz.
pub(crate) const RATE: u32 = 48_000;
/// The channels of the flow. Why: the turret return is one stereo track (headset L/R, XTM.WBSps.ca#91 decision).
pub(crate) const CH: usize = 2;
/// One Opus frame of 20 ms. Why: the browsers send 20 ms frames; concealment works in these steps.
const FRAME: usize = 960;
/// No packet for longer than this: the writer stops. Why: see the file comment (the COMS select reads the age).
const HOLD: Duration = Duration::from_millis(60);
/// The paced write step: 5 ms. Why: the same step as the other paced writers (NDI, AES67 receivers).
const STEP: usize = (RATE / 200) as usize;

/// The Opus decoder of a session, with the loss concealment.
///
/// Why: a gap in the RTP time is a lost packet. libopus fills it from the next packet's FEC (the last 20 ms) and its
/// PLC (more), so that the flow has no hole.
pub(crate) struct Decode {
    dec: Decoder,
    /// The RTP time (48 kHz) that the next packet must have.
    next: Option<u64>,
    out: Vec<f32>,
    /// The samples (each channel) that were concealed.
    pub(crate) concealed: u64,
}

impl Decode {
    /// Makes the decoder (48 kHz stereo). Why: each WHIP session has one.
    pub(crate) fn new() -> Result<Self, String> {
        let dec = Decoder::new(SampleRate::Hz48000, Channels::Stereo).map_err(|e| format!("the Opus decoder: {e}"))?;
        Ok(Decode { dec, next: None, out: vec![0.0; 5760 * CH], concealed: 0 })
    }

    /// Decodes the packet at RTP time `time` into one buffer per channel. A gap before it (up to 1 s) is concealed
    /// first; a late or repeated packet gives nothing.
    ///
    /// Why: ingest writes what this gives into the jitter buffer, in order and without holes.
    pub(crate) fn packet(&mut self, time: u64, data: &[u8]) -> Vec<Vec<f64>> {
        let mut chans = vec![Vec::new(); CH];
        if let Some(exp) = self.next {
            let gap = time as i64 - exp as i64;
            if gap < 0 {
                return chans;
            }
            // PLC and FEC work in steps of 2.5 ms (120 samples).
            let mut left = (gap.min(RATE as i64) as usize) / 120 * 120;
            while left > 0 {
                let n = left.min(FRAME);
                // The last step takes the FEC of this packet: the data of the frame just before it.
                let (src, fec) = if left <= FRAME { (data, true) } else { (&[][..], false) };
                let got = self.dec.decode_float(src, &mut self.out[..n * CH], fec).unwrap_or(0);
                Self::split(&self.out[..got * CH], &mut chans);
                self.concealed += n as u64;
                left -= n;
            }
        }
        if let Ok(n) = self.dec.decode_float(data, &mut self.out, false) {
            Self::split(&self.out[..n * CH], &mut chans);
            self.next = Some(time + n as u64);
        }
        chans
    }

    /// Adds interleaved samples to the channel buffers. Why: libopus gives interleaved stereo; the ring is planar.
    fn split(inter: &[f32], chans: &mut [Vec<f64>]) {
        for f in inter.chunks_exact(CH) {
            for (c, v) in chans.iter_mut().zip(f) {
                c.push(*v as f64);
            }
        }
    }
}

/// The WHIP media of one session: decoder, jitter buffer, paced writer and the flow.
///
/// Why: session.rs gives it each frame and a tick each 5 ms.
pub(crate) struct Ingest {
    id: u64,
    flow: Option<Arc<MxlFlow>>,
    dec: Option<Decode>,
    fifo: Fifo,
    writer: ClockedWriter,
    /// The slips of the earlier writers of this session (a pause makes a new writer).
    slips_before: u64,
    last: Option<Instant>,
    writing: bool,
    peak: Vec<f32>,
}

impl Ingest {
    /// Makes the media of WHIP session `id` and its flow `wbs-webrtc-<peer>`.
    ///
    /// Why: the flow exists from the answer on, so that the router and the COMS find it at once.
    pub(crate) fn new(id: u64, peer: &str) -> Self {
        let e = engine();
        let fid = crate::flow_id(peer);
        let label = format!("WEB RTC {}", peer.to_uppercase());
        let flow = Arc::new(MxlFlow::new(&e.shm_base_dir(), &e.domain_id(), &fid, &label, RATE, CH, RATE as usize * RING_S, 256, "rack"));
        wbs_mxl::register_flow(flow.clone());
        let dec = Decode::new().map_err(|err| state::with(id, |s| s.error = err)).ok();
        wbs_log::info("webrtc", &format!("WHIP session {id}: {peer} into {fid}"));
        Ingest { id, flow: Some(flow), dec, fifo: Fifo::new(CH, RATE), writer: ClockedWriter::default(), slips_before: 0, last: None, writing: false, peak: Vec::new() }
    }
}

impl Media for Ingest {
    fn data(&mut self, d: &MediaData) {
        let Some(dec) = &mut self.dec else { return };
        if d.params.spec().codec != Codec::Opus {
            return;
        }
        let chans = dec.packet(d.time.numer(), &d.data);
        self.fifo.push(&chans);
        peaks_f64(&chans, &mut self.peak);
        self.last = Some(Instant::now());
        let (peak, concealed) = (self.peak.clone(), dec.concealed);
        state::with(self.id, |s| {
            s.packets += 1;
            s.last_packet = Some(Instant::now());
            s.peak = peak;
            s.concealed = concealed;
        });
    }

    fn tick(&mut self, _rtc: &mut Rtc, now: Instant) {
        let Some(flow) = &self.flow else { return };
        let live = self.last.is_some_and(|t| now.duration_since(t) <= HOLD);
        if !live {
            if self.writing {
                // The peer stopped: the head ages, and the next audio starts a new writer at "now".
                self.writing = false;
                self.slips_before += self.writer.slips;
                self.writer = ClockedWriter::default();
                self.fifo = Fifo::new(CH, RATE);
                state::with(self.id, |s| s.peak.iter_mut().for_each(|p| *p = 0.0));
            }
            return;
        }
        self.writing = true;
        let t = media_now(RATE);
        let n = self.writer.due(t, RATE).min(MAX_BLOCK);
        if n >= STEP {
            let chans = self.fifo.take(n);
            self.writer.write_at(flow, t, &chans);
            let slips = self.slips_before + self.writer.slips + self.fifo.underruns + self.fifo.overruns;
            let buffer_ms = (self.fifo.len() as f64 * 1000.0 / RATE as f64).round() as u32;
            state::with(self.id, |s| {
                s.slips = slips;
                s.buffer_ms = buffer_ms;
            });
        }
    }
}

impl Drop for Ingest {
    /// Removes the flow when the session ends. Why: a peer that went must not leave a flow that looks alive.
    fn drop(&mut self) {
        if let Some(f) = self.flow.take() {
            wbs_mxl::unregister_flow(&f.flow_id);
            f.close();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use opus_codec::{Application, Encoder};

    /// Encodes `k` frames of a 1 kHz tone. Why: the decode tests need real Opus packets.
    fn packets(k: usize) -> Vec<Vec<u8>> {
        let mut enc = Encoder::new(SampleRate::Hz48000, Channels::Stereo, Application::Audio).unwrap();
        enc.set_inband_fec(true).unwrap();
        enc.set_packet_loss_perc(10).unwrap();
        let mut out = Vec::new();
        for f in 0..k {
            let pcm: Vec<f32> = (0..FRAME).flat_map(|i| {
                let v = (0.3 * (2.0 * std::f64::consts::PI * 1000.0 * ((f * FRAME + i) as f64) / RATE as f64).sin()) as f32;
                [v, v]
            }).collect();
            let mut p = vec![0u8; 1500];
            let n = enc.encode_float(&pcm, &mut p).unwrap();
            p.truncate(n);
            out.push(p);
        }
        out
    }

    #[test]
    fn frames_in_order_decode_to_20_ms_each() {
        let p = packets(3);
        let mut d = Decode::new().unwrap();
        let n: usize = p.iter().enumerate().map(|(k, x)| d.packet((k * FRAME) as u64, x)[0].len()).sum();
        assert_eq!(n, 3 * FRAME);
        assert_eq!(d.concealed, 0);
    }

    #[test]
    fn a_lost_frame_is_concealed_without_a_hole() {
        let p = packets(5);
        let mut d = Decode::new().unwrap();
        let mut n = 0;
        for k in [0usize, 1, 3, 4] {
            n += d.packet((k * FRAME) as u64, &p[k])[0].len();
        }
        assert_eq!(n, 5 * FRAME, "frame 2 was filled");
        assert_eq!(d.concealed, FRAME as u64);
    }

    #[test]
    fn a_late_packet_gives_nothing() {
        let p = packets(3);
        let mut d = Decode::new().unwrap();
        let _ = d.packet(0, &p[0]);
        let _ = d.packet((2 * FRAME) as u64, &p[2]);
        assert!(d.packet(FRAME as u64, &p[1])[0].is_empty(), "frame 1 came after frame 2");
    }
}
