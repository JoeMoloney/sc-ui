//! How long food, water and oxygen will last, and what the air is like.

use std::collections::VecDeque;

use sc_telemetry_proto::v1::TelemetryStreamResponse as Frame;

use crate::fields::{number, Level};

/// Atmospheres. Less than this is as good as no air.
const VACUUM: f32 = 0.01;
const DAY: f64 = 24.0 * 60.0 * 60.0;

/// Measures how fast a reading falls.
struct Drain {
    /// Time and value, oldest first.
    samples: VecDeque<(f64, f64)>,
    /// Seconds of history to measure over.
    window: f64,
    /// Seconds of history needed for a first answer.
    enough: f64,
}

impl Drain {
    fn new(window: f64, enough: f64) -> Self {
        Self {
            samples: VecDeque::new(),
            window,
            enough,
        }
    }

    fn follow(&mut self, now: f64, value: Option<f64>) {
        let Some(value) = value else {
            self.samples.clear();
            return;
        };
        if let Some(&(time, last)) = self.samples.back() {
            // Start again after a refill, or a gap in the readings.
            if value > last || now - time > 30.0 {
                self.samples.clear();
            } else if now - time < self.window / 60.0 {
                return;
            }
        }
        self.samples.push_back((now, value));
        while self
            .samples
            .front()
            .is_some_and(|(time, _)| now - time > self.window)
        {
            self.samples.pop_front();
        }
    }

    /// Seconds until empty at the measured rate.
    fn left(&self) -> Option<f64> {
        let (&(start, high), &(end, low)) = (self.samples.front()?, self.samples.back()?);
        let (elapsed, used) = (end - start, high - low);
        if elapsed < self.enough || used <= 0.0 {
            return None;
        }
        Some(low * elapsed / used).filter(|left| *left < DAY)
    }
}

pub struct Survival {
    food: Drain,
    water: Drain,
    oxygen: Drain,
}

impl Default for Survival {
    fn default() -> Self {
        Self {
            food: Drain::new(300.0, 20.0),
            water: Drain::new(300.0, 20.0),
            // Oxygen can run out in minutes, so answer sooner.
            oxygen: Drain::new(20.0, 4.0),
        }
    }
}

impl Survival {
    pub fn follow(&mut self, now: f64, frame: &Frame) {
        self.food.follow(now, number(frame, "hunger"));
        self.water.follow(now, number(frame, "thirst"));
        self.oxygen.follow(now, number(frame, "oxygen"));
    }

    pub fn food(&self) -> String {
        label("Food", self.food.left())
    }

    pub fn water(&self) -> String {
        label("Water", self.water.left())
    }

    pub fn oxygen(&self) -> String {
        label("Oxygen", self.oxygen.left())
    }
}

fn label(name: &str, left: Option<f64>) -> String {
    let Some(left) = left else {
        return name.to_owned();
    };
    let seconds = left as u64;
    let minutes = seconds / 60;
    if minutes >= 60 {
        // The rate varies, so more detail would be false precision.
        let minutes = minutes / 5 * 5;
        format!("{name}: {} h {:02} min", minutes / 60, minutes % 60)
    } else if minutes >= 10 {
        format!("{name}: {minutes} min")
    } else {
        format!("{name}: {minutes}:{:02}", seconds % 60)
    }
}

pub fn air(frame: &Frame) -> Option<(&'static str, Level)> {
    let actor = frame.actor.as_ref()?;
    let breathable = actor.environment.as_ref()?.breathable_atmosphere;
    let pressure = actor.vitals.as_ref()?.pressure;
    Some(if breathable {
        ("Breathable", Level::Good)
    } else if pressure < VACUUM {
        ("None", Level::Danger)
    } else {
        ("Not breathable", Level::Warning)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sc_telemetry_proto::v1::{ActorEnvironment, ActorFrame, ActorVitals};

    #[test]
    fn time_left_follows_the_measured_rate() {
        let mut water = Drain::new(300.0, 20.0);
        // 0.6 points a minute from 80.
        for second in 0..=600 {
            let second = f64::from(second);
            water.follow(second, Some(80.0 - second * 0.01));
            assert_eq!(water.left().is_some(), second >= 20.0, "at {second} s");
        }
        assert!(water
            .left()
            .is_some_and(|left| (left - 7_400.0).abs() < 1.0));
        assert!(water.samples.len() <= 62);
    }

    #[test]
    fn a_refill_or_a_gap_starts_again() {
        let mut food = Drain::new(300.0, 20.0);
        let measured = |food: &mut Drain, from: f64| {
            (0..40).for_each(|s| food.follow(from + f64::from(s), Some(50.0 - f64::from(s) * 0.1)));
            food.left().is_some()
        };
        assert!(measured(&mut food, 0.0));
        food.follow(41.0, Some(90.0));
        assert_eq!(food.left(), None);
        assert!(measured(&mut food, 100.0));
        food.follow(200.0, Some(20.0));
        assert_eq!(food.left(), None);
        food.follow(201.0, None);
        assert!(food.samples.is_empty());
    }

    #[test]
    fn a_steady_reading_has_no_time_left() {
        let mut oxygen = Drain::new(20.0, 4.0);
        (0..60).for_each(|second| oxygen.follow(f64::from(second), Some(1.0)));
        assert_eq!(oxygen.left(), None);
    }

    #[test]
    fn times_read_naturally() {
        assert_eq!(label("Food", None), "Food");
        assert_eq!(label("Food", Some(9_999.0)), "Food: 2 h 45 min");
        assert_eq!(label("Food", Some(3_650.0)), "Food: 1 h 00 min");
        assert_eq!(label("Food", Some(1_500.0)), "Food: 25 min");
        assert_eq!(label("Oxygen", Some(270.0)), "Oxygen: 4:30");
    }

    #[test]
    fn air_is_good_bad_or_missing() {
        let with = |breathable_atmosphere, pressure| {
            let frame = Frame {
                actor: Some(ActorFrame {
                    vitals: Some(ActorVitals {
                        pressure,
                        ..Default::default()
                    }),
                    environment: Some(ActorEnvironment {
                        breathable_atmosphere,
                        ..Default::default()
                    }),
                    ..Default::default()
                }),
                ..Default::default()
            };
            air(&frame).map(|(words, _)| words)
        };
        assert_eq!(with(true, 1.0), Some("Breathable"));
        assert_eq!(with(false, 0.8), Some("Not breathable"));
        assert_eq!(with(false, 0.0), Some("None"));
        assert_eq!(air(&Frame::default()), None);
    }
}
