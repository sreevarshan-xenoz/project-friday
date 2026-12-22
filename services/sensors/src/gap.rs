//! Lost microphone audio (roadmap gate G9, item I6).
//!
//! When the machine stalls, a capture can drop samples without saying so:
//! "do not delete the backup" arrives as "delete the backup". Nothing in the
//! samples shows it, but their count does: audio that arrives in real time
//! adds up to the seconds that have passed, and a loss makes it add up to
//! less, for good. [`GapMeter`] watches that, with no timer of its own: it is
//! told each time samples arrive, and does a subtraction.
//!
//! The lag is how far the audio received is behind the clock. A reader that
//! was busy for a while (a transcription) lets the lag grow and then shrink
//! again as the backlog is read, and loses nothing; a loss leaves the lag
//! where it jumped to. So a gap is a lag that is at least [`GAP_SECS`] above
//! where it was, and has stopped moving ([`STEADY_SECS`]). Following the
//! steady lag also absorbs a sound card whose clock runs fast or slow.
//!
//! Numbers (the tests below run them): normal delivery with 40 ms of timing
//! jitter on every read and a clock 500 ppm off for ten minutes never trips
//! it; a single read 150 ms late never does; a stall that loses audio does,
//! by what was lost, two reads after the audio comes back.

use std::time::Instant;

/// Samples per second of everything the meter sees (16 kHz mono).
pub const RATE: f64 = 16_000.0;
/// The least audio lost that counts: two 100 ms frames, about a short word.
pub const GAP_SECS: f64 = 0.2;
/// The lag counts as still when two reads in a row differ by no more than this.
pub const STEADY_SECS: f64 = 0.05;
/// A recording made by a recorder that starts and stops with the process
/// (`pw-record` to a file) starts a little late and stops a little early; a
/// recording this much shorter than the time it ran lost audio.
pub const FILE_SLACK_SECS: f64 = 0.8;

#[derive(Debug, Default)]
pub struct GapMeter {
    origin: Option<Instant>,
    samples: u64,
    prev: f64,
    base: f64,
}

impl GapMeter {
    pub fn new() -> Self {
        Self::default()
    }

    /// `samples` more arrived at `now`. `Some(seconds)` when this read
    /// confirms that much audio was lost since the last steady one.
    pub fn arrive(&mut self, now: Instant, samples: usize) -> Option<f64> {
        self.samples += samples as u64;
        let heard = self.samples as f64 / RATE;
        // The first read defines "on time".
        let origin = *self
            .origin
            .get_or_insert_with(|| now - std::time::Duration::from_secs_f64(heard));
        let lag = now.saturating_duration_since(origin).as_secs_f64() - heard;
        let steady = (lag - self.prev).abs() <= STEADY_SECS;
        self.prev = lag;
        if !steady {
            return None;
        }
        let lost = lag - self.base;
        self.base = lag;
        (lost >= GAP_SECS).then_some(lost)
    }
}

/// Whether a recording of `samples` that ran for `wall_secs` is missing audio.
pub fn file_gap(samples: usize, wall_secs: f64) -> bool {
    wall_secs - samples as f64 / RATE >= FILE_SLACK_SECS
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn at(t0: Instant, secs: f64) -> Instant {
        t0 + Duration::from_secs_f64(secs)
    }

    /// A small deterministic noise in [-1, 1).
    fn noise(seed: &mut u64) -> f64 {
        *seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((*seed >> 33) as f64 / (1u64 << 30) as f64) - 1.0
    }

    /// 100 ms frames on time (audio second `k` read at k, plus jitter and the
    /// clock's drift); returns how many reads said "gap".
    fn clean(secs: usize, jitter: f64, drift: f64) -> usize {
        let t0 = Instant::now();
        let mut m = GapMeter::new();
        let mut seed = 7;
        let mut gaps = 0;
        for k in 1..=secs * 10 {
            let t = k as f64 * 0.1 * (1.0 + drift) + jitter * noise(&mut seed);
            gaps += m.arrive(at(t0, t.max(0.0)), 1600).is_some() as usize;
        }
        gaps
    }

    #[test]
    fn clean_audio_never_trips_it() {
        assert_eq!(clean(600, 0.0, 0.0), 0);
        assert_eq!(clean(600, 0.04, 0.0), 0);
        // A card clock 500 ppm fast and slow, for ten minutes.
        assert_eq!(clean(600, 0.04, 0.0005), 0);
        assert_eq!(clean(600, 0.04, -0.0005), 0);
        // Late starts: the first read comes long after the device opened.
        assert_eq!(clean(60, 0.09, 0.0), 0);
    }

    #[test]
    fn one_late_read_is_not_a_gap() {
        let t0 = Instant::now();
        let mut m = GapMeter::new();
        for k in 1..=100 {
            let late = if k == 50 { 0.15 } else { 0.0 };
            assert!(m.arrive(at(t0, k as f64 * 0.1 + late), 1600).is_none());
        }
    }

    #[test]
    fn a_stall_that_loses_three_seconds_is_found_once() {
        let t0 = Instant::now();
        let mut m = GapMeter::new();
        let mut found = Vec::new();
        // Frames 1..=50 on time, then the capture stops for 3 s and goes on
        // with what comes next: audio second 50 is read at 8 s.
        for k in 1..=100 {
            let t = k as f64 * 0.1 + if k > 50 { 3.0 } else { 0.0 };
            if let Some(lost) = m.arrive(at(t0, t), 1600) {
                found.push((k, lost));
            }
        }
        assert_eq!(found.len(), 1, "{found:?}");
        let (k, lost) = found[0];
        assert_eq!(k, 52, "two reads after the audio came back");
        assert!((lost - 3.0).abs() < 0.01, "{lost}");
    }

    #[test]
    fn a_reader_that_was_busy_loses_nothing() {
        let t0 = Instant::now();
        let mut m = GapMeter::new();
        // The reader is away from 5 s to 8 s; everything waited in the pipe
        // and is read in a burst, then on time again.
        for k in 1..=100 {
            let live = k as f64 * 0.1;
            let t = if (51..=80).contains(&k) {
                8.0 + (k - 50) as f64 * 0.001
            } else {
                live.max(if k > 80 { 8.03 } else { 0.0 })
            };
            assert!(m.arrive(at(t0, t), 1600).is_none(), "frame {k}");
        }
    }

    #[test]
    fn a_reader_that_was_busy_longer_than_the_pipe_holds_finds_what_fell_out() {
        let t0 = Instant::now();
        let mut m = GapMeter::new();
        let mut found = Vec::new();
        // Away for 3 s with room for 2: frames 51..=70 arrive in a burst at
        // 8 s and the 10 after them (1 s) are gone; reading goes on live.
        for k in 1..=90 {
            let t = if k <= 50 {
                k as f64 * 0.1
            } else if k <= 70 {
                8.0 + (k - 50) as f64 * 0.001
            } else {
                (k + 10) as f64 * 0.1
            };
            if let Some(lost) = m.arrive(at(t0, t), 1600) {
                found.push((k, lost));
            }
        }
        assert_eq!(found.len(), 1, "{found:?}");
        assert!((found[0].1 - 1.0).abs() < 0.05, "{found:?}");
    }

    #[test]
    fn a_short_loss_below_the_threshold_is_not_reported() {
        let t0 = Instant::now();
        let mut m = GapMeter::new();
        for k in 1..=100 {
            let t = k as f64 * 0.1 + if k > 50 { 0.12 } else { 0.0 };
            assert!(m.arrive(at(t0, t), 1600).is_none());
        }
    }

    #[test]
    fn polled_reads_of_uneven_size_are_fine() {
        // Windows reads what is there every 20 ms: 10 ms packets, so 160 or
        // 320 samples, a little late each time.
        let t0 = Instant::now();
        let mut m = GapMeter::new();
        let mut seed = 3;
        let mut heard = 0usize;
        for k in 1..=30_000 {
            let t = k as f64 * 0.02 + 0.01 * (1.0 + noise(&mut seed)) * 0.5;
            let want = (t * RATE) as usize - heard;
            let take = (want / 160) * 160;
            if take == 0 {
                continue;
            }
            heard += take;
            assert!(m.arrive(at(t0, t), take).is_none());
        }
    }

    #[test]
    fn a_recording_shorter_than_it_ran_lost_audio() {
        // Late start and early stop: normal.
        assert!(!file_gap(16_000 * 5 - 4_000, 5.0));
        // Three seconds of five missing.
        assert!(file_gap(16_000 * 2, 5.0));
        // Nothing recorded at all.
        assert!(file_gap(0, 2.0));
    }
}
