// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! WHEP (WebRTC-HTTP Egress Protocol) out: an MXL (Media eXchange Layer) flow, encoded to Opus (48 kHz stereo, 20 milliseconds frames, 128 kb/s, in-band FEC (Forward Error Correction)) and sent to the peer.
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
use wbs_rackio::{peaks, Reader, MAXIMUM_BLOCK};

/// One Opus frame: 20 milliseconds at 48 kHz. Why: the frame size that all browsers take.
const FRAME: usize = 960;
/// The bit rate. Why: the turret return decision (XTM.WBSps.ca#91): one stereo track at 128 kb/s.
const BITRATE: i32 = 128_000;

/// Gives two channels from a flow's block: a mono flow goes to both, a wider flow gives its first two.
///
/// Why: the Opus track is stereo; the flows of the Tap are 1 … 64 channels.
pub(crate) fn stereo(block: &[Vec<f32>]) -> [Vec<f32>; 2] {
    match block {
        [] => [Vec::new(), Vec::new()],
        [mono] => [mono.clone(), mono.clone()],
        [left, right, ..] => [left.clone(), right.clone()],
    }
}

/// The WHEP media of one session: the flow's reader, the Opus encoder and the RTP (Real-time Transport Protocol) time.
///
/// Why: session.rs gives it a tick each 5 milliseconds; each tick sends the whole frames that the flow has.
pub(crate) struct Egress {
    id: u64,
    source_flow: String,
    reader: Option<Reader>,
    cursor: usize,
    tries: Instant,
    encoder: Option<Encoder>,
    mid: Option<Mid>,
    /// Interleaved stereo samples not yet sent (less than one frame after each tick).
    pending_samples: Vec<f32>,
    rtp: u64,
    packet_buffer: Vec<u8>,
    peak: Vec<f32>,
}

impl Egress {
    /// Makes the media of WHEP session `id`, which sends flow `source_flow`. Why: lib.rs calls it for each WHEP offer.
    pub(crate) fn new(id: u64, source_flow: &str) -> Self {
        let encoder = Encoder::new(SampleRate::Hz48000, Channels::Stereo, Application::Audio)
            .and_then(|mut new_encoder| {
                new_encoder.set_bitrate(Bitrate::Custom(BITRATE))?;
                new_encoder.set_inband_fec(true)?;
                new_encoder.set_packet_loss_perc(10)?;
                Ok(new_encoder)
            })
            .map_err(|encoder_error| state::with(id, |session| session.error = format!("the Opus encoder: {encoder_error}")))
            .ok();
        wbs_log::information("webrtc", &format!("WHEP session {id}: {source_flow} out"));
        Egress {
            id,
            source_flow: source_flow.to_string(),
            reader: None,
            cursor: 0,
            tries: Instant::now() - Duration::from_secs(10),
            encoder,
            mid: None,
            pending_samples: Vec::new(),
            rtp: 0,
            packet_buffer: vec![0u8; 1500],
            peak: Vec::new(),
        }
    }

    /// Opens the flow (once a second until it exists). Why: a WHEP player can connect before its flow is written.
    fn open(&mut self) {
        if self.reader.is_some() || self.tries.elapsed() < Duration::from_secs(1) {
            return;
        }
        self.tries = Instant::now();
        match Reader::open(&self.source_flow) {
            Some(reader) if reader.rate() == 48_000 => {
                self.cursor = reader.head().unwrap_or(0);
                state::with(self.id, |session| session.error.clear());
                self.reader = Some(reader);
            }
            Some(reader) => state::with(self.id, |session| session.error = format!("{}: {} Hz (48 kHz only)", self.source_flow, reader.rate())),
            None => state::with(self.id, |session| session.error = format!("{} not found", self.source_flow)),
        }
    }

    /// Reads the flow's new samples into `pending_samples`. Why: the frames are cut from `pending_samples` in 20 milliseconds steps.
    fn read(&mut self) {
        let Some(reader) = &self.reader else { return };
        let Some(head) = reader.head() else {
            self.reader = None;
            return;
        };
        let ring_length = reader.ring_length().max(1);
        let mut sample_count = (head + ring_length - self.cursor) % ring_length;
        // Behind by more than one block: skip to the newest block, not a burst.
        if sample_count > MAXIMUM_BLOCK {
            self.cursor = (head + ring_length - MAXIMUM_BLOCK) % ring_length;
            sample_count = MAXIMUM_BLOCK;
        }
        if sample_count == 0 {
            return;
        }
        let [left, right] = stereo(&reader.read(self.cursor, sample_count));
        self.cursor = (self.cursor + sample_count) % ring_length;
        peaks(&[left.clone(), right.clone()], &mut self.peak);
        for (left_sample, right_sample) in left.iter().zip(&right) {
            self.pending_samples.extend([*left_sample, *right_sample]);
        }
    }
}

impl Media for Egress {
    fn added(&mut self, mid: Mid, direction: Direction) {
        if matches!(direction, Direction::SendOnly | Direction::SendRecv) {
            self.mid = Some(mid);
        }
    }

    fn tick(&mut self, rtc: &mut Rtc, now: Instant) {
        self.open();
        self.read();
        // Not connected, or nothing to send to: the samples are dropped, so that the first frame is fresh.
        let (Some(mid), Some(encoder)) = (self.mid, self.encoder.as_mut()) else {
            self.pending_samples.clear();
            return;
        };
        if !rtc.is_connected() || wbs_common::profile::refuse_transmit().is_some() {
            self.pending_samples.clear();
            return;
        }
        let mut sent = 0u64;
        while self.pending_samples.len() >= FRAME * 2 {
            let Ok(packet_length) = encoder.encode_float(&self.pending_samples[..FRAME * 2], &mut self.packet_buffer) else { break };
            self.pending_samples.drain(..FRAME * 2);
            let Some(writer) = rtc.writer(mid) else { break };
            let Some(payload_type) = writer.payload_params().find(|payload| payload.spec().codec == Codec::Opus).map(|payload| payload.pt()) else { break };
            if writer.write(payload_type, now, MediaTime::new(self.rtp, Frequency::FORTY_EIGHT_KHZ), self.packet_buffer[..packet_length].to_vec()).is_err() {
                break;
            }
            self.rtp += FRAME as u64;
            sent += 1;
        }
        if sent > 0 {
            let peak = self.peak.clone();
            state::with(self.id, |session| {
                session.packets += sent;
                session.last_packet = Some(now);
                session.peak = peak;
                session.buffer_milliseconds = 0;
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
