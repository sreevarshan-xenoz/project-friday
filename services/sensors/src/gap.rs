//! Lost microphone audio (roadmap gate G9, item I6).
//!
//! When the machine stalls, a capture can drop samples without saying so:
//! "do not delete the backup" arrives as "delete the backup". Nothing in the
//! samples shows it, but their count does: audio that arrives in real time
//! adds up to the seconds that have passed. [`GapMeter`] is told each read
//! (when it came, how many samples) and keeps one number per read, the lag:
//! the clock's elapsed time minus the audio received.
//!
//! A late read only ever ADDS to the lag, and the lag comes back down once the
//! reader has caught up. Lost audio never comes back: the lag stays up. So the
//! true offset is the lowest lag over a stretch of reads, not the last one.
//!
//! An utterance's loss is the lowest lag from its end onward minus the lowest
//! lag in a stretch that starts a lookback before it began, so several small
//! losses add up, nothing resets in the middle, and a loss long before the
//! utterance is not blamed on it. (A loss just before the first word may have
//! taken it; and the lookback must reach back past a reader that was away, which
//! a pipe holds without loss for about two seconds, to a live read. For the
//! frames of a microphone that is [`PIPE_LOOKBACK_SECS`], two seconds, so a loss
//! in the two seconds before an utterance is blamed on it; for a sensor that
//! is polled once a second it is [`POLL_LOOKBACK_SECS`].) The verdict is made at the end of
//! the utterance ([`GapMeter::judge`]): when the lag is not raised the answer is
//! "clean" at once and a clean utterance waits for nothing; when it is raised
//! the reader may only be behind, so the verdict reads what is already
//! buffered (that costs no waiting) and then waits, at most [`DRAIN_SECS`] on
//! the clock, for the backlog to drain ("clean") or for the raised lag to
//! stay ("gap"). A stream that stalls for the whole wait, or ends, while it
//! is still unclear is a gap ([`settle`] never waits longer). Every caller
//! treats a gap as "do nothing".
//!
//! Clock: [`clock_secs`] is `CLOCK_BOOTTIME` on Linux, which keeps counting
//! while the machine is suspended (a suspend in the middle of a sentence is lost
//! audio and shows as a jump in the lag); `CLOCK_MONOTONIC` and std's `Instant`
//! on Linux do not. On Windows it is std's `Instant`
//! (`QueryPerformanceCounter`), the nearest thing there; whether it counts a
//! sleep depends on the machine and is unverified (hardware pass).
//!
//! Numbers (the tests run them): [`GAP_SECS`] is 0.05 s. A "not" or a "no"
//! lasts about 0.2 s and one PipeWire quantum is 21 to 43 ms, so this catches a
//! word and two quanta lost together, and misses a single quantum (a click, not
//! a word) and anything under 50 ms in total. As low as real timing allows:
//! with reads 3 ms late on average, 1 in 100 of them up to 150 ms late, a
//! backlog after every pause, a card clock 500 ppm off and ten minutes of
//! streaming, no clean utterance was ever flagged; the lag of the reads that
//! decide would have to stay 50 ms above the quiet lag for half a second.
//! A reader that was away is not a loss: whatever the pipe held comes back at
//! once and is read before the verdict. A capture that really stops for 0.5 s
//! with nothing buffered cannot be told from a loss and is treated as one (the
//! safe side). [`OPEN_SLACK_SECS`] covers the Windows hold, which has only a
//! whole recording and the time its microphone was open.

/// Samples per second of everything the meter sees (16 kHz mono).
pub const RATE: f64 = 16_000.0;
/// The least audio lost, in one utterance, that counts.
pub const GAP_SECS: f64 = 0.05;
/// Audio this long before an utterance's first sample is looked at, for the
/// frames of a microphone read as they come (see the module doc).
pub const PIPE_LOOKBACK_SECS: f64 = 2.0;
/// The same for a sensor that is polled about once a second.
pub const POLL_LOOKBACK_SECS: f64 = 1.0;
/// How long, after its end, a raised lag may stay before it counts as a loss.
pub const DRAIN_SECS: f64 = 0.5;
/// The stretch (from the guard) whose lowest lag is the quiet one.
const BASE_SECS: f64 = 10.0;
/// What a sound card's clock may be off (the allowance grows with the time
/// between the quiet read and the judged one).
const DRIFT: f64 = 500e-6;
/// Reads older than this are forgotten.
const KEEP_SECS: f64 = 60.0;
/// The Windows hold has a whole recording and the time since the microphone gave its first sound: a
/// recording this much shorter than that lost audio (counted from the first sound, so a slow first
/// packet is not a loss; the stop is when the key came up, and the last read follows it).
pub const OPEN_SLACK_SECS: f64 = 0.3;

/// Seconds on a clock that counts suspend (see the module doc).
pub fn clock_secs() -> f64 {
    #[cfg(target_os = "linux")]
    {
        let mut ts = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        // SAFETY: a valid pointer to a timespec, a clock every kernel has.
        unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut ts) };
        ts.tv_sec as f64 + ts.tv_nsec as f64 * 1e-9
    }
    #[cfg(not(target_os = "linux"))]
    {
        use std::sync::OnceLock;
        static START: OnceLock<std::time::Instant> = OnceLock::new();
        START
            .get_or_init(std::time::Instant::now)
            .elapsed()
            .as_secs_f64()
    }
}

#[derive(Debug, Clone, Copy)]
struct Read {
    /// Samples received up to and including this read.
    end: u64,
    t: f64,
    lag: f64,
}

/// What the reads so far say about a stretch of audio.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Clean,
    /// The lag is raised on every read so far: the reader may only be behind
    /// (more reads will show), or audio was lost (they will not).
    Unclear,
}

#[derive(Debug, Default)]
pub struct GapMeter {
    origin: Option<f64>,
    samples: u64,
    reads: std::collections::VecDeque<Read>,
}

impl GapMeter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Samples received so far.
    pub fn samples(&self) -> u64 {
        self.samples
    }

    /// `n` more samples arrived at `t` (seconds, [`clock_secs`]).
    pub fn arrive(&mut self, t: f64, n: usize) {
        if n == 0 {
            return;
        }
        self.samples += n as u64;
        let heard = self.samples as f64 / RATE;
        // The first read defines "on time"; the lowest lag later corrects it.
        let origin = *self.origin.get_or_insert(t - heard);
        self.reads.push_back(Read {
            end: self.samples,
            t,
            lag: (t - origin) - heard,
        });
        while self.reads.len() > 1 && t - self.reads[0].t > KEEP_SECS {
            self.reads.pop_front();
        }
    }

    /// Was audio lost in the samples `from..to` (positions in the stream), or
    /// in the `lookback_secs` before `from`?
    pub fn judge(&self, from: u64, to: u64, lookback_secs: f64) -> Verdict {
        let n = self.reads.len();
        if n == 0 {
            return Verdict::Clean;
        }
        let to_i = self.reads.partition_point(|r| r.end < to);
        if to_i >= n {
            return Verdict::Unclear;
        }
        let back = (lookback_secs * RATE) as u64;
        let i0 = self
            .reads
            .partition_point(|r| r.end <= from.saturating_sub(back))
            .min(to_i);
        let t0 = self.reads[i0].t;
        let (mut base, mut t_base) = (f64::MAX, t0);
        for r in self.reads.range(i0..=to_i) {
            if r.t - t0 > BASE_SECS {
                break;
            }
            if r.lag < base {
                base = r.lag;
                t_base = r.t;
            }
        }
        for r in self.reads.range(to_i..) {
            let allow = DRIFT * (r.t - t_base).max(0.0);
            if r.lag - base - allow < GAP_SECS {
                return Verdict::Clean;
            }
        }
        Verdict::Unclear
    }
}

/// The final answer for `from..to`: `true` when audio was lost. While it is
/// unclear, `more` reads one more thing from the stream: it is given the
/// time (on [`clock_secs`]) by which something must have come, [`DRAIN_SECS`]
/// after `now`, and returns `false` when nothing came by then or the stream
/// ended. What is already buffered is always read, however late it is by
/// then, so a reader that was only behind finds its backlog and is clean; a
/// stream that stalls for the whole wait, or ends, or still shows the raised
/// lag when its buffer is empty, is a gap.
pub fn settle(
    meter: &mut GapMeter,
    from: u64,
    to: u64,
    lookback_secs: f64,
    now: f64,
    mut more: impl FnMut(&mut GapMeter, f64) -> bool,
) -> bool {
    let deadline = now + DRAIN_SECS;
    loop {
        match meter.judge(from, to, lookback_secs) {
            Verdict::Clean => return false,
            Verdict::Unclear => {
                if !more(meter, deadline) {
                    return true;
                }
            }
        }
    }
}

/// Whether a recording of `samples` that ran for `wall_secs` is missing audio
/// (`slack_secs`: [`OPEN_SLACK_SECS`]).
pub fn file_gap(samples: usize, wall_secs: f64, slack_secs: f64) -> bool {
    wall_secs - samples as f64 / RATE >= slack_secs
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small deterministic noise in [0, 1).
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> f64 {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (self.0 >> 11) as f64 / (1u64 << 53) as f64
        }
    }

    /// A simulated capture read in 100 ms frames. Frame `k` is complete at
    /// `0.1 (k + 1)` on the capture clock (which may be off by `drift`) plus
    /// every loss before it; the reader gets to it after its pauses and its
    /// timing noise, and a backlog is read back to back.
    #[derive(Default, Clone)]
    struct Stream {
        frames: usize,
        /// (before frame, seconds of audio lost there)
        losses: Vec<(usize, f64)>,
        /// (from, until) clock seconds the reader is away.
        pauses: Vec<(f64, f64)>,
        drift: f64,
        jitter_mean: f64,
        spike_chance: f64,
        spike_max: f64,
        /// Seconds the reader needs per frame when it is behind.
        drain_cost: f64,
        seed: u64,
    }

    impl Stream {
        fn arrivals(&self) -> Vec<f64> {
            let mut rng = Rng(self.seed | 1);
            let mut out: Vec<f64> = Vec::new();
            for k in 0..self.frames {
                let lost: f64 = self
                    .losses
                    .iter()
                    .filter(|(at, _)| *at <= k)
                    .map(|(_, d)| d)
                    .sum();
                let complete = 0.1 * (k + 1) as f64 * (1.0 + self.drift) + lost;
                let mut free = out.last().map_or(0.0, |t| t + self.drain_cost);
                for &(a, b) in &self.pauses {
                    if complete >= a && free < b && complete < b + 0.1 {
                        free = free.max(b);
                    }
                }
                let mut late = -self.jitter_mean * (1.0 - rng.next()).ln();
                if rng.next() < self.spike_chance {
                    late += self.spike_max * rng.next();
                }
                out.push(complete.max(free) + late);
            }
            // Reads come in order.
            for i in 1..out.len() {
                if out[i] < out[i - 1] {
                    out[i] = out[i - 1];
                }
            }
            out
        }

        /// The verdict for a piece of frames `a..=b` as a reader would get it:
        /// reads up to `b`, then more only while it is unclear.
        fn piece(&self, arrivals: &[f64], a: usize, b: usize) -> bool {
            let f = 1600u64;
            let mut m = GapMeter::new();
            for &t in &arrivals[..=b] {
                m.arrive(t, 1600);
            }
            let mut next = b + 1;
            settle(
                &mut m,
                a as u64 * f,
                (b as u64 + 1) * f,
                PIPE_LOOKBACK_SECS,
                arrivals[b],
                |m, deadline| {
                    if next >= arrivals.len() {
                        return false;
                    }
                    let t = arrivals[next];
                    // Something that came by the deadline, or was already in
                    // the buffer (read back to back), is read.
                    let buffered = t - arrivals[next - 1] <= self.drain_cost.max(0.005) + 1e-6;
                    if t <= deadline || buffered {
                        m.arrive(t, 1600);
                        next += 1;
                        true
                    } else {
                        false
                    }
                },
            )
        }
    }

    fn normal() -> Stream {
        Stream {
            frames: 6000,
            jitter_mean: 0.003,
            spike_chance: 0.01,
            spike_max: 0.15,
            seed: 11,
            ..Stream::default()
        }
    }

    /// Every piece of 5 to 45 frames, at a stride, of a clean stream.
    fn flagged_clean(s: &Stream) -> usize {
        let arr = s.arrivals();
        let mut flagged = 0;
        let mut rng = Rng(5);
        let mut a = 30;
        while a + 50 < s.frames {
            let b = a + 4 + (rng.next() * 40.0) as usize;
            flagged += s.piece(&arr, a, b) as usize;
            a = b + 3 + (rng.next() * 20.0) as usize;
        }
        flagged
    }

    #[test]
    fn clean_streams_are_never_flagged() {
        assert_eq!(flagged_clean(&normal()), 0);
        // A card clock 500 ppm slow and fast.
        for drift in [0.0005, -0.0005] {
            let s = Stream { drift, ..normal() };
            assert_eq!(flagged_clean(&s), 0, "drift {drift}");
        }
        // The reader away now and then (a transcription: 0.4 to 1.8 s, the
        // pipe holds it all), the backlog read back to back.
        let mut s = normal();
        let mut rng = Rng(9);
        let mut at = 12.0;
        while at < 560.0 {
            s.pauses.push((at, at + 0.4 + rng.next() * 1.4));
            at += 5.0 + rng.next() * 20.0;
        }
        assert_eq!(flagged_clean(&s), 0);
        // Hours of a drifting card: the quiet lag follows it.
        let s = Stream {
            frames: 144_000,
            drift: 0.0005,
            ..normal()
        };
        assert_eq!(flagged_clean(&s), 0, "four hours at 500 ppm");
    }

    #[test]
    fn a_backlog_is_read_before_the_verdict_however_slowly_it_drains() {
        // Away 0.3 s: 3 frames wait. The reader takes 50 ms a frame while
        // behind (twice as fast as the stream): drained in 0.3 s.
        let quick = Stream {
            frames: 200,
            pauses: vec![(5.0, 5.3)],
            drain_cost: 0.05,
            ..Stream::default()
        };
        let arr = quick.arrivals();
        for end in 48..64 {
            assert!(!quick.piece(&arr, 30, end), "end {end}");
        }
        // 0.25 s behind and 95 ms a frame: it takes 5 s to catch up, but
        // every frame is already in the buffer, so it is read, not waited
        // for: no loss, no flag.
        let slow = Stream {
            drain_cost: 0.095,
            ..quick.clone()
        };
        let arr = slow.arrivals();
        for end in 48..64 {
            assert!(!slow.piece(&arr, 30, end), "end {end}");
        }
    }

    #[test]
    fn a_stall_that_does_not_end_is_a_gap_and_does_not_wait_for_ever() {
        // The closing read is 0.3 s late and nothing ever comes after it.
        let s = Stream {
            frames: 60,
            pauses: vec![(4.9, 5.2)],
            ..Stream::default()
        };
        let arr = s.arrivals();
        let b = 49;
        let mut m = GapMeter::new();
        for &t in &arr[..=b] {
            m.arrive(t, 1600);
        }
        let mut asked = 0;
        let gap = settle(
            &mut m,
            30 * 1600,
            (b as u64 + 1) * 1600,
            PIPE_LOOKBACK_SECS,
            arr[b],
            |_, deadline| {
                asked += 1;
                assert!((deadline - arr[b] - DRAIN_SECS).abs() < 1e-9);
                false
            },
        );
        assert!(gap);
        assert_eq!(asked, 1, "one question, no loop");
    }

    #[test]
    fn a_stall_that_resumes_with_everything_buffered_is_clean_and_with_a_loss_is_not() {
        // The reader is away 1.4 s and the 14 frames wait in the pipe: read at
        // once, nothing is lost. A frame that comes 0.6 s after the closing
        // read is no reason for a gap when the rest is buffered behind it.
        let clean = Stream {
            frames: 120,
            pauses: vec![(4.0, 5.4)],
            ..Stream::default()
        };
        let arr = clean.arrivals();
        for end in 35..60 {
            assert!(!clean.piece(&arr, 30, end), "end {end}");
        }
        // The same stall with 0.4 s of audio gone: the lag stays up.
        let lost = Stream {
            losses: vec![(45, 0.4)],
            ..clean.clone()
        };
        let arr = lost.arrivals();
        assert!(lost.piece(&arr, 30, 50));
    }

    #[test]
    fn a_loss_above_the_threshold_is_always_found() {
        let mut rng = Rng(77);
        let mut missed = Vec::new();
        for case in 0..400 {
            let a = 40 + (rng.next() * 100.0) as usize;
            let len = 4 + (rng.next() * 40.0) as usize;
            let b = a + len;
            // Where the loss falls: from the lookback before the piece to
            // its last frame (the closing read included).
            let lo = a.saturating_sub(19);
            let at = lo + (rng.next() * (b - lo + 1) as f64) as usize;
            let total = 0.06 + rng.next() * 3.0;
            // One loss, or the same total in up to six small ones.
            let parts = 1 + (rng.next() * 6.0) as usize;
            let mut losses = Vec::new();
            for p in 0..parts {
                let place = (at + p * len / parts / 2).min(b);
                losses.push((place, total / parts as f64));
            }
            // Quiet losses of tiny parts would fall under the threshold when
            // spread: keep the total above it by construction (>= 0.06).
            let pauses = if case % 3 == 0 {
                vec![(a as f64 * 0.1 - 1.5, a as f64 * 0.1 + 0.3)]
            } else {
                vec![]
            };
            // A card clock 500 ppm fast or slow, or true.
            let drift = [0.0, 0.0005, -0.0005][case % 3];
            let s = Stream {
                frames: b + 60,
                losses,
                pauses,
                drift,
                seed: case as u64 + 1,
                ..normal()
            };
            let arr = s.arrivals();
            if !s.piece(&arr, a, b) {
                missed.push((case, a, b, at, total, parts));
            }
        }
        assert!(missed.is_empty(), "missed {missed:?}");
    }

    #[test]
    fn a_loss_on_the_closing_read_or_at_the_end_of_the_recording_is_found() {
        for last in [true, false] {
            let s = Stream {
                frames: 80,
                // The loss is just before the frame that closes the piece.
                losses: vec![(50, 0.3)],
                ..Stream::default()
            };
            let arr = s.arrivals();
            // The recording ends with the closing read (nothing after it)
            // or goes on.
            let arr = if last { arr[..51].to_vec() } else { arr };
            assert!(s.piece(&arr, 30, 50), "last read: {last}");
        }
    }

    #[test]
    fn a_loss_long_before_the_piece_is_not_blamed_on_it() {
        let s = Stream {
            frames: 400,
            losses: vec![(20, 2.0)],
            ..Stream::default()
        };
        let arr = s.arrivals();
        // The piece starts 5 s after the loss; the lookback is two.
        assert!(!s.piece(&arr, 70, 90));
        // One that starts right after it, is.
        assert!(s.piece(&arr, 21, 35));
    }

    #[test]
    fn a_suspend_in_the_middle_is_a_loss() {
        // The clock kept counting through 20 s of suspend: audio resumes.
        let s = Stream {
            frames: 300,
            losses: vec![(100, 20.0)],
            ..Stream::default()
        };
        let arr = s.arrivals();
        assert!(s.piece(&arr, 90, 110));
    }

    #[test]
    fn nothing_is_flagged_when_nothing_happened_and_it_costs_no_wait() {
        let s = Stream {
            frames: 100,
            ..Stream::default()
        };
        let arr = s.arrivals();
        let mut m = GapMeter::new();
        for &t in &arr[..=40] {
            m.arrive(t, 1600);
        }
        // Clean at the closing read: no more reading was needed.
        assert_eq!(
            m.judge(30 * 1600, 41 * 1600, PIPE_LOOKBACK_SECS),
            Verdict::Clean
        );
    }

    #[test]
    fn a_recording_shorter_than_it_ran_lost_audio() {
        assert!(!file_gap(16_000 * 5 - 4_000, 5.0, OPEN_SLACK_SECS));
        assert!(file_gap(16_000 * 5 - 20_000, 5.0, OPEN_SLACK_SECS));
        assert!(file_gap(16_000 * 2, 5.0, OPEN_SLACK_SECS));
        assert!(file_gap(0, 2.0, OPEN_SLACK_SECS));
        assert!(file_gap(16_000, 1.4, OPEN_SLACK_SECS));
        assert!(!file_gap(16_000, 1.2, OPEN_SLACK_SECS));
    }

    #[test]
    fn the_clock_runs_forward() {
        let a = clock_secs();
        let b = clock_secs();
        assert!(b >= a);
    }
}
