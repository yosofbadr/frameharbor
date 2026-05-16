//! Turns byte counters into a steady speed and time remaining.

use std::time::Duration;

/// How long a change in speed takes to show.
const SMOOTHING_SECS: f64 = 3.0;

/// How long to measure before showing a number at all.
const WARM_UP: Duration = Duration::from_secs(1);

/// A smoothed rate of change of a counter that only grows.
#[derive(Debug, Default)]
pub(crate) struct Rate {
    per_second: f64,
    first: Option<Duration>,
    last: (Duration, u64),
}

impl Rate {
    /// Records the counter's value at `now`, measured from any fixed start.
    pub fn sample(&mut self, now: Duration, total: u64) {
        let Some(first) = self.first else {
            self.first = Some(now);
            self.last = (now, total);
            return;
        };
        let (then, before) = self.last;
        let step = now.saturating_sub(then).as_secs_f64();
        if step <= 0.0 {
            return;
        }
        let current = total.saturating_sub(before) as f64 / step;
        // A plain average at first, then an exponential one.
        let average = step / (now - first).as_secs_f64();
        let weight = average.max(1.0 - (-step / SMOOTHING_SECS).exp());
        self.per_second += (current - self.per_second) * weight;
        self.last = (now, total);
    }

    /// Units per second, once there is enough to go on.
    pub fn get(&self) -> Option<f64> {
        let measured = self.last.0.saturating_sub(self.first?);
        (measured >= WARM_UP && self.per_second >= 1.0).then_some(self.per_second)
    }
}

/// Time remaining that counts down smoothly instead of following every change
/// in speed.
#[derive(Debug, Default)]
pub(crate) struct Countdown {
    last: Option<(Duration, f64)>,
}

impl Countdown {
    pub fn update(&mut self, now: Duration, remaining: u64, rate: Option<f64>) -> Option<u64> {
        let estimate = remaining as f64 / rate?;
        let seconds = match self.last {
            None => estimate,
            Some((then, seconds)) => {
                let step = now.saturating_sub(then).as_secs_f64();
                let expected = (seconds - step).max(0.0);
                let weight = 1.0 - (-step / SMOOTHING_SECS).exp();
                expected + (estimate - expected) * weight
            }
        };
        self.last = Some((now, seconds));
        Some(seconds.ceil() as u64)
    }
}

/// Four decimals: finer than any progress bar, and short in JSON.
pub(crate) fn fraction(done: u64, total: u64) -> f64 {
    if total == 0 {
        return 1.0;
    }
    ((done as f64 / total as f64).min(1.0) * 1e4).floor() / 1e4
}

#[cfg(test)]
mod tests {
    use super::*;

    const TICK: Duration = Duration::from_millis(100);

    #[test]
    fn nothing_is_shown_before_the_rate_is_stable() {
        let mut rate = Rate::default();
        for tick in 0..10 {
            rate.sample(TICK * tick, u64::from(tick) * 100);
            assert_eq!(rate.get(), None);
        }
        rate.sample(TICK * 10, 1000);
        assert_eq!(rate.get().map(f64::round), Some(1000.0));
    }

    #[test]
    fn a_stalled_counter_never_shows_a_rate() {
        let mut rate = Rate::default();
        for tick in 0..50 {
            rate.sample(TICK * tick, 0);
        }
        assert_eq!(rate.get(), None);
    }

    #[test]
    fn the_rate_follows_a_change_within_seconds() {
        let mut rate = Rate::default();
        let mut total = 0;
        for tick in 0..200 {
            total += if tick < 100 { 10_000 } else { 1_000 };
            rate.sample(TICK * tick, total);
        }
        let shown = rate.get().unwrap();
        assert!((10_000.0..15_000.0).contains(&shown), "{shown}");
    }

    #[test]
    fn bursts_do_not_shake_the_countdown() {
        let (mut rate, mut countdown) = (Rate::default(), Countdown::default());
        let (mut done, mut shown) = (0_u64, Vec::new());
        for tick in 0..300 {
            // One large write every half second, nothing in between.
            done += if tick % 5 == 0 { 5_000 } else { 0 };
            let now = TICK * tick;
            rate.sample(now, done);
            shown.extend(countdown.update(now, 400_000 - done, rate.get()));
        }
        for pair in shown.windows(2) {
            assert!(pair[0].abs_diff(pair[1]) <= 2, "{pair:?}");
        }
        let last = *shown.last().unwrap();
        assert!((8..=13).contains(&last), "{last}");
    }

    #[test]
    fn fractions_stay_in_range() {
        assert_eq!(fraction(0, 0), 1.0);
        assert_eq!(fraction(0, 10), 0.0);
        assert_eq!(fraction(99_999, 100_000), 0.9999);
        assert_eq!(fraction(11, 10), 1.0);
    }
}
