// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The jitter buffer of a WHIP session: the decoded Opus frames go in when they arrive; the paced writer
//! (ingest.rs) takes the samples out on the clock.
//!
//! Why a separate file: to absorb the network's jitter is one job, apart from the decode and the flow (ingest.rs).
//! The same design as the NDI receivers' buffer (NDI.WBSps.ca fifo.rs); a module repo does not import another.

use std::collections::VecDeque;

/// The jitter that the buffer absorbs above one frame: 30 ms.
///
/// Why: Opus frames come each 20 ms, a few ms early or late on a LAN. One frame plus 30 ms holds a late frame and
/// keeps the backup leg's delay near 50 ms (XTM.WBSps.ca#91: the backup steps on a switch, it is not aligned).
pub(crate) const JITTER_S: f64 = 0.030;

/// The buffer above its target that is kept before the oldest samples go: 100 ms.
///
/// Why: a peer whose clock is faster than the Tap's fills the buffer slowly. Without a limit, the delay grows.
pub(crate) const HEADROOM_S: f64 = 0.100;

/// The samples of one session between the network and the ring, with its underruns and overruns.
///
/// Why: the paced writer writes `rate` samples each second on the TAI clock, whatever the network does.
pub(crate) struct Fifo {
    chans: Vec<VecDeque<f64>>,
    rate: u32,
    /// The largest frame seen, in samples.
    frame: usize,
    /// True after the buffer filled to its target; false again when it goes empty.
    primed: bool,
    pub(crate) underruns: u64,
    pub(crate) overruns: u64,
}

impl Fifo {
    /// Makes an empty buffer of `ch` channels at `rate` Hz. Why: each session has one.
    pub(crate) fn new(ch: usize, rate: u32) -> Self {
        Fifo { chans: vec![VecDeque::new(); ch], rate, frame: 0, primed: false, underruns: 0, overruns: 0 }
    }

    /// Gives the level the buffer fills to before it gives audio. Why: `take` waits for it after an empty buffer.
    pub(crate) fn target(&self) -> usize {
        self.frame + (self.rate as f64 * JITTER_S) as usize
    }

    /// Gives the samples in the buffer (each channel). Why: GET /api/webrtc gives `.buffer_ms`.
    pub(crate) fn len(&self) -> usize {
        self.chans.first().map_or(0, VecDeque::len)
    }

    /// Puts one decoded frame into the buffer. Above the target plus HEADROOM_S, the oldest samples go down to the
    /// target (one overrun). Why: the session calls this for each frame; it never writes the ring itself.
    pub(crate) fn push(&mut self, frame: &[Vec<f64>]) {
        let n = frame.iter().map(Vec::len).min().unwrap_or(0);
        if frame.len() != self.chans.len() || n == 0 {
            return;
        }
        self.frame = self.frame.max(n).min(self.rate as usize / 10);
        for (q, c) in self.chans.iter_mut().zip(frame) {
            q.extend(&c[..n]);
        }
        if self.len() > self.target() + (self.rate as f64 * HEADROOM_S) as usize {
            let drop = self.len() - self.target();
            for q in &mut self.chans {
                q.drain(..drop);
            }
            self.overruns += 1;
        }
    }

    /// Takes `n` samples of each channel. Before the buffer has filled to its target, and when it goes empty, the
    /// missing samples are silence; going empty while primed is one underrun.
    ///
    /// Why: the ring must move by exactly `n` samples on the clock.
    pub(crate) fn take(&mut self, n: usize) -> Vec<Vec<f64>> {
        if !self.primed && self.len() >= self.target() {
            self.primed = true;
        }
        let have = if self.primed { self.len().min(n) } else { 0 };
        if self.primed && have < n {
            self.underruns += 1;
            self.primed = false;
        }
        self.chans
            .iter_mut()
            .map(|q| {
                let mut v: Vec<f64> = q.drain(..have).collect();
                v.resize(n, 0.0);
                v
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jittered_frames_pass_without_a_slip() {
        let mut f = Fifo::new(2, 48_000);
        // 20 ms frames that arrive up to 10 ms early or late; the writer takes 5 ms each 5 ms.
        let frame = vec![vec![0.5; 960]; 2];
        let mut arrive: Vec<f64> = (0..200).map(|k| (k as f64 * 20.0 + [10.0, -8.0, 0.0][k % 3]).max(0.0)).collect();
        arrive.sort_by(f64::total_cmp);
        let (mut next, mut started) = (0usize, false);
        for t in (0..4000).step_by(5) {
            while next < arrive.len() && arrive[next] <= t as f64 {
                f.push(&frame);
                next += 1;
            }
            let out = f.take(240);
            started |= out[0][0] != 0.0;
        }
        assert!(started);
        assert_eq!((f.underruns, f.overruns), (0, 0));
    }

    #[test]
    fn empty_and_full_each_count_one() {
        let mut f = Fifo::new(1, 48_000);
        f.push(&[vec![0.1; 7000]]);
        assert_eq!(f.take(6240)[0][0], 0.1, "primed at the target (100 ms frame + 30 ms)");
        let _ = f.take(1000);
        assert_eq!(f.underruns, 1, "went empty while primed");
        for _ in 0..12 {
            f.push(&[vec![0.1; 960]]);
        }
        assert_eq!(f.overruns, 1, "above the target and the headroom");
        assert_eq!(f.len(), f.target());
    }
}
