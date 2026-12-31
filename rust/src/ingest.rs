// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! WHIP in: a peer's Opus audio, decoded (lost frames concealed) and written on the clock into the MXL (Media eXchange Layer) flow
//! `wbs-webrtc-<peer>` (48 kHz, 2 channels).
//!
//! Why a separate file: the receive side of a session is one job, apart from the connection (session.rs) and the
//! send side (egress.rs). lib.rs makes an `Ingest` for each WHIP session.
//!
//! The flow is the backup leg of the COMS A/B select (COMS.WBSps.ca failover.rs): the select reads the age of its
//! write head. So the writer stops when no packet came for 60 milliseconds: the head ages and the select does not take a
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
use wbs_rackio::{lock, peaks_of_double_samples, MAXIMUM_BLOCK, RING_SECONDS};

/// The rate of the flow and of Opus. Why: Opus in WebRTC is always 48 kHz.
pub(crate) const RATE: u32 = 48_000;
/// The channels of the flow. Why: the turret return is one stereo track (headset L/R, XTM.WBSps.ca#91 decision).
pub(crate) const CHANNELS: usize = 2;
/// One Opus frame of 20 milliseconds. Why: the browsers send 20 milliseconds frames; concealment works in these steps.
const FRAME: usize = 960;
/// No packet for longer than this: the writer stops. Why: see the file comment (the COMS select reads the age).
const HOLD: Duration = Duration::from_millis(60);
/// The paced write step: 5 milliseconds. Why: the same step as the other paced writers (NDI (Network Device Interface), AES67 receivers).
const STEP: usize = (RATE / 200) as usize;

/// The Opus decoder of a session, with the loss concealment.
///
/// Why: a gap in the RTP (Real-time Transport Protocol) time is a lost packet. libopus fills it from the next packet's FEC (Forward Error Correction) (the last 20 milliseconds) and its
/// PLC (Packet Loss Concealment) (more), so that the flow has no hole.
pub(crate) struct Decode {
    decoder: Decoder,
    /// The RTP time (48 kHz) that the next packet must have.
    next: Option<u64>,
    out: Vec<f32>,
    /// The samples (each channel) that were concealed.
    pub(crate) concealed: u64,
}

impl Decode {
    /// Makes the decoder (48 kHz stereo). Why: each WHIP session has one.
    pub(crate) fn new() -> Result<Self, String> {
        let decoder = Decoder::new(SampleRate::Hz48000, Channels::Stereo).map_err(|opus_error| format!("the Opus decoder: {opus_error}"))?;
        Ok(Decode { decoder, next: None, out: vec![0.0; 5760 * CHANNELS], concealed: 0 })
    }

    /// Decodes the packet at RTP time `time` into one buffer per channel. A gap before it (up to 1 s) is concealed
    /// first; a late or repeated packet gives nothing.
    ///
    /// Why: ingest writes what this gives into the jitter buffer, in order and without holes.
    pub(crate) fn packet(&mut self, time: u64, data: &[u8]) -> Vec<Vec<f64>> {
        let mut channels = vec![Vec::new(); CHANNELS];
        if let Some(expected_time) = self.next {
            let gap = time as i64 - expected_time as i64;
            if gap < 0 {
                return channels;
            }
            // PLC and FEC work in steps of 2.5 milliseconds (120 samples).
            let mut left = (gap.min(RATE as i64) as usize) / 120 * 120;
            while left > 0 {
                let step_samples = left.min(FRAME);
                // The last step takes the FEC of this packet: the data of the frame just before it.
                let (source, fec) = if left <= FRAME { (data, true) } else { (&[][..], false) };
                let got = self.decoder.decode_float(source, &mut self.out[..step_samples * CHANNELS], fec).unwrap_or(0);
                Self::split(&self.out[..got * CHANNELS], &mut channels);
                self.concealed += step_samples as u64;
                left -= step_samples;
            }
        }
        if let Ok(decoded_samples) = self.decoder.decode_float(data, &mut self.out, false) {
            Self::split(&self.out[..decoded_samples * CHANNELS], &mut channels);
            self.next = Some(time + decoded_samples as u64);
        }
        channels
    }

    /// Adds interleaved samples to the channel buffers. Why: libopus gives interleaved stereo; the ring is planar.
    fn split(interleaved: &[f32], channels: &mut [Vec<f64>]) {
        for frame_samples in interleaved.chunks_exact(CHANNELS) {
            for (channel, sample) in channels.iter_mut().zip(frame_samples) {
                channel.push(*sample as f64);
            }
        }
    }
}

/// The WHIP media of one session: decoder, jitter buffer, paced writer and the flow.
///
/// Why: session.rs gives it each frame and a tick each 5 milliseconds.
pub(crate) struct Ingest {
    id: u64,
    flow: Option<Arc<MxlFlow>>,
    decoder: Option<Decode>,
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
        let mxl_engine = engine();
        let flow_identifier = crate::flow_id(peer);
        let label = format!("WEB RTC {}", peer.to_uppercase());
        let flow = Arc::new(MxlFlow::new(&mxl_engine.shared_memory_base_folder(), &mxl_engine.domain_id(), &flow_identifier, &label, RATE, CHANNELS, RATE as usize * RING_SECONDS, 256, "rack"));
        wbs_mxl::register_flow(flow.clone());
        let decoder = Decode::new().map_err(|decoder_error| state::with(id, |session| session.error = decoder_error)).ok();
        wbs_log::information("webrtc", &format!("WHIP session {id}: {peer} into {flow_identifier}"));
        Ingest { id, flow: Some(flow), decoder, fifo: Fifo::new(CHANNELS, RATE), writer: ClockedWriter::default(), slips_before: 0, last: None, writing: false, peak: Vec::new() }
    }
}

impl Media for Ingest {
    fn data(&mut self, media_data: &MediaData) {
        let Some(decoder) = &mut self.decoder else { return };
        if media_data.params.spec().codec != Codec::Opus {
            return;
        }
        let channels = decoder.packet(media_data.time.numer(), &media_data.data);
        self.fifo.push(&channels);
        peaks_of_double_samples(&channels, &mut self.peak);
        self.last = Some(Instant::now());
        let (peak, concealed) = (self.peak.clone(), decoder.concealed);
        state::with(self.id, |session| {
            session.packets += 1;
            session.last_packet = Some(Instant::now());
            session.peak = peak;
            session.concealed = concealed;
        });
    }

    fn tick(&mut self, _rtc: &mut Rtc, now: Instant) {
        let Some(flow) = &self.flow else { return };
        let live = self.last.is_some_and(|last_packet_time| now.duration_since(last_packet_time) <= HOLD);
        if !live {
            if self.writing {
                // The peer stopped: the head ages, and the next audio starts a new writer at "now".
                self.writing = false;
                self.slips_before += self.writer.slips;
                self.writer = ClockedWriter::default();
                self.fifo = Fifo::new(CHANNELS, RATE);
                state::with(self.id, |session| session.peak.iter_mut().for_each(|peak| *peak = 0.0));
            }
            return;
        }
        self.writing = true;
        let media_time = media_now(RATE);
        let due_samples = self.writer.due(media_time, RATE).min(MAXIMUM_BLOCK);
        if due_samples >= STEP {
            let channels = self.fifo.take(due_samples);
            self.writer.write_at(flow, media_time, &channels);
            let slips = self.slips_before + self.writer.slips + self.fifo.underruns + self.fifo.overruns;
            let buffer_milliseconds = (self.fifo.sample_count() as f64 * 1000.0 / RATE as f64).round() as u32;
            state::with(self.id, |session| {
                session.slips = slips;
                session.buffer_milliseconds = buffer_milliseconds;
            });
        }
    }
}

impl Drop for Ingest {
    /// Removes the flow when the session ends. Why: a peer that went must not leave a flow that looks alive. Only its own
    /// flow: when the peer connected again, the new session's flow of the same id is listed now, and it stays.
    fn drop(&mut self) {
        if let Some(flow) = self.flow.take() {
            unregister_this_flow(&flow);
            flow.close();
        }
    }
}

/// Takes `flow` out of the Tap's flow list only when it is the listed one.
///
/// Why: a new session of the same peer lists its flow under the same id while the old session ends. A removal by id
/// (`wbs_mxl::unregister_flow`) then took the new flow out, and the return and the router lost the peer.
fn unregister_this_flow(flow: &Arc<MxlFlow>) {
    lock(&wbs_mxl::REGISTERED).retain(|listed| !Arc::ptr_eq(listed, flow));
}

#[cfg(test)]
mod tests {
    use super::*;
    use opus_codec::{Application, Encoder};

    /// Encodes `frame_count` frames of a 1 kHz tone. Why: the decode tests need real Opus packets.
    fn packets(frame_count: usize) -> Vec<Vec<u8>> {
        let mut encoder = Encoder::new(SampleRate::Hz48000, Channels::Stereo, Application::Audio).unwrap();
        encoder.set_inband_fec(true).unwrap();
        encoder.set_packet_loss_perc(10).unwrap();
        let mut out = Vec::new();
        for frame_index in 0..frame_count {
            let pcm: Vec<f32> = (0..FRAME).flat_map(|sample_index| {
                let sample = (0.3 * (2.0 * std::f64::consts::PI * 1000.0 * ((frame_index * FRAME + sample_index) as f64) / RATE as f64).sin()) as f32;
                [sample, sample]
            }).collect();
            let mut packet = vec![0u8; 1500];
            let packet_length = encoder.encode_float(&pcm, &mut packet).unwrap();
            packet.truncate(packet_length);
            out.push(packet);
        }
        out
    }

    /// Checks that the end of an old session leaves the new flow of the same peer in the list.
    #[test]
    fn an_old_session_does_not_remove_the_new_flow_of_its_peer() {
        let folder = std::env::temp_dir().join(format!("wbs-webrtc-flows-{}", std::process::id()));
        let flow = || Arc::new(MxlFlow::new(&folder.to_string_lossy(), "dom", "wbs-webrtc-test-reconnect-flow", "TEST", RATE, CHANNELS, 4800, 256, "rack"));
        let is_listed = |wanted: &Arc<MxlFlow>| wbs_mxl::registered_flows().iter().any(|listed| Arc::ptr_eq(listed, wanted));
        let (old, new) = (flow(), flow());
        wbs_mxl::register_flow(old.clone());
        wbs_mxl::register_flow(new.clone());
        unregister_this_flow(&old);
        assert!(is_listed(&new), "the new flow stays");
        unregister_this_flow(&new);
        assert!(!is_listed(&new), "its own session removes it");
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn frames_in_order_decode_to_20_milliseconds_each() {
        let packet_list = packets(3);
        let mut decode = Decode::new().unwrap();
        let sample_count: usize = packet_list.iter().enumerate().map(|(frame_index, packet)| decode.packet((frame_index * FRAME) as u64, packet)[0].len()).sum();
        assert_eq!(sample_count, 3 * FRAME);
        assert_eq!(decode.concealed, 0);
    }

    #[test]
    fn a_lost_frame_is_concealed_without_a_hole() {
        let packet_list = packets(5);
        let mut decode = Decode::new().unwrap();
        let mut sample_count = 0;
        for frame_index in [0usize, 1, 3, 4] {
            sample_count += decode.packet((frame_index * FRAME) as u64, &packet_list[frame_index])[0].len();
        }
        assert_eq!(sample_count, 5 * FRAME, "frame 2 was filled");
        assert_eq!(decode.concealed, FRAME as u64);
    }

    #[test]
    fn a_late_packet_gives_nothing() {
        let packet_list = packets(3);
        let mut decode = Decode::new().unwrap();
        let _ = decode.packet(0, &packet_list[0]);
        let _ = decode.packet((2 * FRAME) as u64, &packet_list[2]);
        assert!(decode.packet(FRAME as u64, &packet_list[1])[0].is_empty(), "frame 1 came after frame 2");
    }
}
