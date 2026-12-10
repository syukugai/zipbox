//! Throughput from the percentage 7-Zip prints.
//!
//! The console tool reports the percentage of the input it has read, not
//! the bytes; the total size is known before the run starts, so the rate
//! is `Δ(percent / 100 * total) / Δt`.  The percentage moves in steps of
//! one to five, so the rate is taken over a window instead of between
//! two neighbouring reports: a single step would look like a spike or
//! like zero.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// How far back a rate may look.  Long enough to bridge a one-percent
/// step on a large file, short enough to react when the speed changes.
const WINDOW: Duration = Duration::from_secs(3);

/// Below this span a rate is noise: one report, or two in the same tick.
const MIN_SPAN: Duration = Duration::from_millis(400);

/// Bytes per second of the running job.
#[derive(Debug, Default)]
pub struct SpeedMeter {
    total: Option<u64>,
    samples: VecDeque<(Instant, u64)>,
    last_percent: i32,
    rate: Option<f64>,
}

impl SpeedMeter {
    pub fn new() -> Self {
        SpeedMeter::default()
    }

    /// Starts a new measurement.  `None` means the job's size is
    /// unknown, so no rate can be shown.
    pub fn set_total(&mut self, total: Option<u64>) {
        self.total = total.filter(|bytes| *bytes > 0);
        self.last_percent = -1;
        self.samples.clear();
        self.rate = None;
    }

    /// Forgets the job entirely.
    pub fn reset(&mut self) {
        self.total = None;
        self.last_percent = -1;
        self.samples.clear();
        self.rate = None;
    }

    /// The last rate, if one has been measured.
    pub fn rate(&self) -> Option<f64> {
        self.rate
    }

    /// Feeds one progress report and returns the current rate.
    ///
    /// A percentage that goes backwards means the job moved on to the
    /// next archive: the old samples no longer describe the same work.
    pub fn sample(&mut self, percent: i32, now: Instant) -> Option<f64> {
        let total = self.total?;
        let percent = percent.clamp(0, 100);
        if percent <= 0 {
            return self.rate;
        }
        if percent < self.last_percent {
            self.samples.clear();
        }
        self.last_percent = percent;

        let done = total.saturating_mul(percent as u64) / 100;
        self.samples.push_back((now, done));
        while let Some((when, _)) = self.samples.front() {
            if now.saturating_duration_since(*when) > WINDOW {
                self.samples.pop_front();
            } else {
                break;
            }
        }

        // No usable window (first report, a stall, a pause) means the
        // old rate no longer describes anything: do not keep showing it.
        self.rate = None;
        if let Some((when, then)) = self.samples.front().copied() {
            let span = now.saturating_duration_since(when);
            if span >= MIN_SPAN && done > then {
                self.rate = Some((done - then) as f64 / span.as_secs_f64());
            }
        }
        self.rate
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(base: Instant, millis: u64) -> Instant {
        base + Duration::from_millis(millis)
    }

    #[test]
    fn without_a_total_there_is_no_rate() {
        let mut meter = SpeedMeter::new();
        let base = Instant::now();
        assert_eq!(meter.sample(50, at(base, 1000)), None);
        assert_eq!(meter.rate(), None);
    }

    #[test]
    fn forty_percent_of_a_gibibyte_in_one_and_a_half_seconds() {
        let mut meter = SpeedMeter::new();
        meter.set_total(Some(1024 * 1024 * 1024));
        let base = Instant::now();
        assert_eq!(meter.sample(0, at(base, 0)), None);
        meter.sample(10, at(base, 500));
        meter.sample(20, at(base, 1000));
        meter.sample(30, at(base, 1500));
        // The window starts at the first usable sample (10% at 0.5 s).
        let rate = meter.sample(50, at(base, 2000)).expect("a rate");
        let expected = (1024.0 * 1024.0 * 1024.0 * 0.4) / 1.5;
        assert!((rate - expected).abs() < 1.0, "{rate} != {expected}");
    }

    #[test]
    fn the_window_forgets_old_samples() {
        let mut meter = SpeedMeter::new();
        meter.set_total(Some(100 * 1024 * 1024));
        let base = Instant::now();
        // Slow at first, then fast: the first samples fall out of the
        // three-second window, so the rate follows the recent speed.
        meter.sample(5, at(base, 0));
        meter.sample(10, at(base, 5000));
        meter.sample(20, at(base, 5500));
        meter.sample(40, at(base, 6000));
        let rate = meter.sample(60, at(base, 6500)).expect("a rate");
        // 50% of 100 MiB in the last 1.5 s, roughly 33.3 MiB/s.
        assert!(rate > 31.0 * 1024.0 * 1024.0, "{rate}");
        assert!(rate < 36.0 * 1024.0 * 1024.0, "{rate}");
    }

    #[test]
    fn a_new_archive_starts_a_new_measurement() {
        let mut meter = SpeedMeter::new();
        meter.set_total(Some(10 * 1024 * 1024));
        let base = Instant::now();
        meter.sample(90, at(base, 0));
        let before = meter.sample(100, at(base, 1000));
        assert!(before.is_some());
        // The batch moves to the next archive: total changes and the
        // percentage starts again.
        meter.set_total(Some(200 * 1024 * 1024));
        assert_eq!(meter.rate(), None);
        meter.sample(5, at(base, 1500));
        let after = meter.sample(25, at(base, 2000)).expect("a rate");
        // 20% of 200 MiB in half a second = 80 MiB/s.
        assert!((after - 80.0 * 1024.0 * 1024.0).abs() < 1.0, "{after}");
    }

    #[test]
    fn a_pause_drops_the_stale_rate() {
        let mut meter = SpeedMeter::new();
        meter.set_total(Some(10 * 1024 * 1024));
        let base = Instant::now();
        meter.sample(10, at(base, 0));
        meter.sample(50, at(base, 1000));
        assert!(meter.rate().is_some());
        // No reports for four seconds: the next one has no old sample to
        // compare with and the rate is gone, not a bogus spike.
        assert_eq!(meter.sample(50, at(base, 5000)), None);
        assert_eq!(meter.rate(), None);
    }

    #[test]
    fn a_zero_total_is_treated_as_unknown() {
        let mut meter = SpeedMeter::new();
        meter.set_total(Some(0));
        let base = Instant::now();
        assert_eq!(meter.sample(50, at(base, 1000)), None);
    }
}
