// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The jitter buffer of a WHIP session: the decoded Opus frames go in when they arrive; the paced writer
//! (ingest.rs) takes the samples out on the clock.
//!
//! Why a separate file: to absorb the network's jitter is one job, apart from the decode and the flow (ingest.rs).
//! The same design as the NDI (Network Device Interface) receivers' buffer (NDI.WBSps.ca fifo.rs); a module repository does not import another.

use std::collections::VecDeque;

/// The jitter that the buffer absorbs above one frame: 30 milliseconds.
///
/// Why: Opus frames come each 20 milliseconds, a few milliseconds early or late on a LAN (Local Area Network). One frame plus 30 milliseconds holds a late frame and
/// keeps the backup leg's delay near 50 milliseconds (XTM.WBSps.ca#91: the backup steps on a switch, it is not aligned).
pub(crate) const JITTER_SECONDS: f64 = 0.030;

/// The buffer above its target that is kept before the oldest samples go: 100 milliseconds.
///
/// Why: a peer whose clock is faster than the Tap's fills the buffer slowly. Without a limit, the delay grows.
pub(crate) const HEADROOM_SECONDS: f64 = 0.100;

/// The samples of one session between the network and the ring, with its underruns and overruns.
///
/// Why: the paced writer writes `rate` samples each second on the TAI (International Atomic Time) clock, whatever the network does.
pub(crate) struct Fifo {
    channels: Vec<VecDeque<f64>>,
    rate: u32,
    /// The largest frame seen, in samples.
    frame: usize,
    /// True after the buffer filled to its target; false again when it goes empty.
    primed: bool,
    pub(crate) underruns: u64,
    pub(crate) overruns: u64,
}

impl Fifo {
    /// Makes an empty buffer of `channel_count` channels at `rate` hertz. Why: each session has one.
    pub(crate) fn new(channel_count: usize, rate: u32) -> Self {
        Fifo { channels: vec![VecDeque::new(); channel_count], rate, frame: 0, primed: false, underruns: 0, overruns: 0 }
    }

    /// Gives the level the buffer fills to before it gives audio. Why: `take` waits for it after an empty buffer.
    pub(crate) fn target(&self) -> usize {
        self.frame + (self.rate as f64 * JITTER_SECONDS) as usize
    }

    /// Gives the samples in the buffer (each channel). Why: GET /api/webrtc gives `.buffer_ms`.
    pub(crate) fn sample_count(&self) -> usize {
        self.channels.first().map_or(0, VecDeque::len)
    }

    /// Puts one decoded frame into the buffer. Above the target plus HEADROOM_SECONDS, the oldest samples go down to the
    /// target (one overrun). Why: the session calls this for each frame; it never writes the ring itself.
    pub(crate) fn push(&mut self, frame: &[Vec<f64>]) {
        let sample_count = frame.iter().map(Vec::len).min().unwrap_or(0);
        if frame.len() != self.channels.len() || sample_count == 0 {
            return;
        }
        self.frame = self.frame.max(sample_count).min(self.rate as usize / 10);
        for (channel_queue, channel_samples) in self.channels.iter_mut().zip(frame) {
            channel_queue.extend(&channel_samples[..sample_count]);
        }
        if self.sample_count() > self.target() + (self.rate as f64 * HEADROOM_SECONDS) as usize {
            let drop = self.sample_count() - self.target();
            for channel_queue in &mut self.channels {
                channel_queue.drain(..drop);
            }
            self.overruns += 1;
        }
    }

    /// Takes `sample_count` samples of each channel. Before the buffer has filled to its target, and when it goes empty, the
    /// missing samples are silence; going empty while primed is one underrun.
    ///
    /// Why: the ring must move by exactly `sample_count` samples on the clock.
    pub(crate) fn take(&mut self, sample_count: usize) -> Vec<Vec<f64>> {
        if !self.primed && self.sample_count() >= self.target() {
            self.primed = true;
        }
        let have = if self.primed { self.sample_count().min(sample_count) } else { 0 };
        if self.primed && have < sample_count {
            self.underruns += 1;
            self.primed = false;
        }
        self.channels
            .iter_mut()
            .map(|channel_queue| {
                let mut samples: Vec<f64> = channel_queue.drain(..have).collect();
                samples.resize(sample_count, 0.0);
                samples
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jittered_frames_pass_without_a_slip() {
        let mut fifo = Fifo::new(2, 48_000);
        // 20 milliseconds frames that arrive up to 10 milliseconds early or late; the writer takes 5 milliseconds each 5 milliseconds.
        let frame = vec![vec![0.5; 960]; 2];
        let mut arrive: Vec<f64> = (0..200).map(|frame_index| (frame_index as f64 * 20.0 + [10.0, -8.0, 0.0][frame_index % 3]).max(0.0)).collect();
        arrive.sort_by(f64::total_cmp);
        let (mut next, mut started) = (0usize, false);
        for time_milliseconds in (0..4000).step_by(5) {
            while next < arrive.len() && arrive[next] <= time_milliseconds as f64 {
                fifo.push(&frame);
                next += 1;
            }
            let out = fifo.take(240);
            started |= out[0][0] != 0.0;
        }
        assert!(started);
        assert_eq!((fifo.underruns, fifo.overruns), (0, 0));
    }

    #[test]
    fn empty_and_full_each_count_one() {
        let mut fifo = Fifo::new(1, 48_000);
        fifo.push(&[vec![0.1; 7000]]);
        assert_eq!(fifo.take(6240)[0][0], 0.1, "primed at the target (100 milliseconds frame + 30 milliseconds)");
        let _ = fifo.take(1000);
        assert_eq!(fifo.underruns, 1, "went empty while primed");
        for _ in 0..12 {
            fifo.push(&[vec![0.1; 960]]);
        }
        assert_eq!(fifo.overruns, 1, "above the target and the headroom");
        assert_eq!(fifo.sample_count(), fifo.target());
    }
}
