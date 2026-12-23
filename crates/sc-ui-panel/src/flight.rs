//! Height, descent and heading near the ground, for flying when you can't see it.

use egui::{pos2, vec2, Align2, FontId, Rect, Sense, Ui};
use sc_telemetry_proto::v1::{
    TelemetryStreamResponse as Frame, VehicleComponentDeploymentState as Deployment,
};

use crate::{
    big, card, color, dim,
    fields::{is_crew, Level},
    stat, stroke,
    style::accent,
    AMBER, DIM, EDGE, TEXT, TRACK,
};

/// Above this the ground doesn't matter yet.
const CEILING: f32 = 100_000.0;
/// Away from planets, show the card only this close to a surface, such as a landing pad.
const NEAR_SURFACE: f32 = 2_000.0;
/// Roughly where quantum travel unlocks above a planet. From experience, not from the game's
/// data, and it may differ between planets.
const QUANTUM_HEIGHT: f32 = 11_000.0;
/// A descent this slow is a normal touchdown, however low.
const GENTLE: f32 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flight {
    /// Metres above whatever is directly below.
    height: f32,
    sea_level: Option<f32>,
    speed: f32,
    /// Metres per second, positive when climbing.
    climb: f32,
    heading: f32,
    gear_up: bool,
}

impl Flight {
    /// `None` when landed, away from any surface, or not flying the ship.
    pub fn read(frame: &Frame) -> Option<Self> {
        let flight = frame.vehicle.as_ref()?.state.as_ref()?.flight.as_ref()?;
        let (now, state) = (flight.instruments.as_ref()?, flight.state.as_ref()?);
        let height = now.radar_altitude;
        let limit = if now.altitude.is_some() {
            CEILING
        } else {
            NEAR_SURFACE
        };
        // Zero and huge heights are how the game says there is nothing below.
        if state.is_landed || is_crew(frame) || !(height > 0.0 && height < limit) {
            return None;
        }
        Some(Self {
            height,
            sea_level: now.altitude,
            speed: now.speed,
            climb: now.vertical_speed_indicator,
            heading: now.heading,
            gear_up: state.gear == Some(Deployment::Retracted as i32),
        })
    }

    /// Seconds to the ground, if it is level and the descent doesn't change.
    fn time_to_ground(&self) -> Option<f32> {
        (self.climb < -0.5).then(|| self.height / -self.climb)
    }

    fn danger(&self) -> Level {
        match self.time_to_ground() {
            Some(_) if self.climb > -GENTLE => Level::Good,
            Some(seconds) if seconds < 6.0 => Level::Danger,
            Some(seconds) if seconds < 15.0 => Level::Warning,
            _ => Level::Good,
        }
    }

    /// Degrees above the horizon that the ship is moving, not where its nose points.
    fn path_angle(&self) -> Option<f32> {
        (self.speed > 1.0).then(|| {
            (self.climb / self.speed)
                .clamp(-1.0, 1.0)
                .asin()
                .to_degrees()
        })
    }

    fn needs_gear(&self) -> bool {
        self.gear_up && self.height < 150.0 && self.climb < -0.5 && self.speed < 100.0
    }

    /// How far there is to climb before quantum travel, near a planet.
    fn quantum_hint(&self) -> Option<String> {
        let left = QUANTUM_HEIGHT - self.sea_level?;
        Some(if left > 0.0 {
            format!("Quantum in {:.1} km", (left / 1000.0).max(0.1))
        } else {
            "Quantum height reached".to_owned()
        })
    }

    /// Metres that the height tape spans: closer in as the ground nears.
    fn span(&self) -> f32 {
        [100.0, 400.0, 2_000.0, 10_000.0, 40_000.0]
            .into_iter()
            .find(|span| self.height < span * 0.75)
            .unwrap_or(200_000.0)
    }
}

pub fn flight_card(ui: &mut Ui, flight: &Flight) {
    let ink = color(flight.danger());
    card(ui, "FLIGHT", |ui| {
        compass(ui, flight.heading);
        ui.columns(3, |columns| {
            tape(&mut columns[0], flight);
            path(&mut columns[1], flight);
            let ui = &mut columns[2];
            ui.spacing_mut().item_spacing.y = 6.0;
            let direction = if flight.climb < 0.0 { "down" } else { "up" };
            let rate = format!("{:.1} m/s {direction}", flight.climb.abs());
            ui.label(egui::RichText::new("Vertical speed").size(17.0).color(DIM));
            big(ui, &rate, 28.0, ink);
            match flight.time_to_ground() {
                Some(left) if left < 600.0 => {
                    let left = left as u32;
                    let words = format!("Ground in {}:{:02}", left / 60, left % 60);
                    big(ui, &words, 24.0, ink);
                }
                Some(_) => dim(ui, "Ground is over 10 minutes away"),
                None => match flight.quantum_hint() {
                    Some(hint) => big(ui, &hint, 24.0, accent()),
                    None => dim(ui, "Not descending"),
                },
            }
            if flight.needs_gear() {
                big(ui, "GEAR UP", 26.0, AMBER);
            } else if let Some(sea_level) = flight.sea_level {
                stat(ui, "Above sea level", &metres(sea_level));
            }
        });
    });
}

fn compass(ui: &mut Ui, heading: f32) {
    const EACH_WAY: f32 = 60.0;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
    let painter = ui.painter_at(rect);
    let per_degree = rect.width() / (EACH_WAY * 2.0);
    let first = ((heading - EACH_WAY) / 5.0).ceil() as i32;
    let last = ((heading + EACH_WAY) / 5.0).floor() as i32;
    for mark in (first..=last).map(|step| step * 5) {
        let x = rect.center().x + (mark as f32 - heading) * per_degree;
        let labelled = mark % 15 == 0;
        let length = if labelled { 9.0 } else { 5.0 };
        painter.vline(x, rect.top()..=rect.top() + length, stroke(1.5, DIM));
        // The number at the centre covers its nearest labels.
        if labelled && (x - rect.center().x).abs() > 45.0 {
            let name = match mark.rem_euclid(360) {
                0 => "N".to_owned(),
                90 => "E".to_owned(),
                180 => "S".to_owned(),
                270 => "W".to_owned(),
                degrees => format!("{degrees:03}"),
            };
            let font = FontId::proportional(16.0);
            painter.text(
                pos2(x, rect.bottom()),
                Align2::CENTER_BOTTOM,
                name,
                font,
                DIM,
            );
        }
    }
    let degrees = (heading.round() as i32).rem_euclid(360);
    painter.text(
        pos2(rect.center().x, rect.bottom() + 3.0),
        Align2::CENTER_BOTTOM,
        format!("{degrees:03}°"),
        FontId::proportional(26.0),
        accent(),
    );
}

/// A vertical scale that moves past the ship's height, with the ground rising from below.
fn tape(ui: &mut Ui, flight: &Flight) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 170.0), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 6.0, TRACK.gamma_multiply(0.5));
    let span = flight.span();
    let middle = rect.center().y;
    let y_of = |height: f32| middle + (flight.height - height) / span * rect.height();

    let ground = y_of(0.0);
    if ground < rect.bottom() {
        let earth = Rect::from_min_max(pos2(rect.left(), ground), rect.max);
        let ink = color(flight.danger());
        painter.rect_filled(earth, 0.0, ink.gamma_multiply(0.22));
        painter.hline(rect.x_range(), ground, stroke(3.0, ink));
    }
    let step = span / 5.0;
    let lowest = ((flight.height - span / 2.0) / step).ceil().max(0.0) as i32;
    let highest = ((flight.height + span / 2.0) / step).floor() as i32;
    for mark in (lowest..=highest).map(|mark| mark as f32 * step) {
        let y = y_of(mark);
        painter.hline(rect.left()..=rect.left() + 14.0, y, stroke(1.5, DIM));
        // Leave room for the reading in the middle; the ground needs no label.
        if mark > 0.0 && (y - middle).abs() > 26.0 {
            let at = pos2(rect.left() + 22.0, y);
            let font = FontId::proportional(16.0);
            painter.text(at, Align2::LEFT_CENTER, metres(mark), font, DIM);
        }
    }
    let reading = Rect::from_center_size(rect.center(), vec2(rect.width(), 42.0));
    painter.rect_filled(reading, 4.0, crate::CARD);
    painter.hline(rect.x_range(), reading.top(), stroke(1.0, EDGE));
    painter.hline(rect.x_range(), reading.bottom(), stroke(1.0, EDGE));
    let font = FontId::proportional(32.0);
    let words = metres(flight.height);
    painter.text(rect.center(), Align2::CENTER_CENTER, words, font, TEXT);
}

/// The way the ship is moving, against a level horizon.
fn path(ui: &mut Ui, flight: &Flight) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 170.0), Sense::hover());
    let painter = ui.painter_at(rect);
    let start = pos2(rect.left() + 40.0, rect.center().y);
    let length = (rect.width() - 80.0).min(rect.height() - 20.0);
    painter.extend(egui::Shape::dashed_line(
        &[start, pos2(rect.right() - 10.0, start.y)],
        stroke(1.5, DIM),
        8.0,
        6.0,
    ));
    let Some(angle) = flight.path_angle() else {
        let at = pos2(rect.center().x, rect.bottom());
        let font = FontId::proportional(18.0);
        painter.text(at, Align2::CENTER_BOTTOM, "Holding still", font, DIM);
        return;
    };
    // Steep paths use the half height; level ones the width.
    let turn = -angle.to_radians();
    let reach = (rect.height() / 2.0 - 12.0) / turn.sin().abs().max(0.01);
    let along = vec2(turn.cos(), turn.sin()) * length.min(reach);
    painter.arrow(start, along, stroke(4.0, color(flight.danger())));
    painter.circle_filled(start, 6.0, TEXT);
    // On the empty side of the horizon.
    let (y, align) = if angle < 0.0 {
        (rect.top(), Align2::RIGHT_TOP)
    } else {
        (rect.bottom(), Align2::RIGHT_BOTTOM)
    };
    let words = format!("Path {angle:+.0}°");
    let font = FontId::proportional(20.0);
    painter.text(pos2(rect.right() - 10.0, y), align, words, font, TEXT);
}

fn metres(value: f32) -> String {
    if value.abs() >= 10_000.0 {
        format!("{:.1} km", value / 1000.0)
    } else {
        format!("{value:.0} m")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sc_telemetry_proto::v1::*;

    fn frame(height: f32, altitude: Option<f32>, is_landed: bool) -> Frame {
        let flight = VehicleFlight {
            instruments: Some(VehicleFlightInstruments {
                radar_altitude: height,
                altitude,
                ..Default::default()
            }),
            state: Some(VehicleFlightState {
                is_landed,
                ..Default::default()
            }),
            ..Default::default()
        };
        Frame {
            vehicle: Some(VehicleFrame {
                state: Some(VehicleState {
                    flight: Some(flight),
                    ..Default::default()
                }),
            }),
            ..Default::default()
        }
    }

    fn moving(height: f32, speed: f32, climb: f32) -> Flight {
        Flight {
            height,
            sea_level: None,
            speed,
            climb,
            heading: 0.0,
            gear_up: true,
        }
    }

    #[test]
    fn the_card_shows_only_in_flight_near_a_surface() {
        assert!(Flight::read(&frame(19_873.0, Some(19_876.0), false)).is_some());
        assert!(Flight::read(&frame(60.0, None, false)).is_some());
        assert!(Flight::read(&frame(5.0, None, true)).is_none());
        assert!(Flight::read(&frame(0.0, None, false)).is_none());
        assert!(Flight::read(&frame(f32::MAX, None, false)).is_none());
        assert!(Flight::read(&frame(f32::NAN, Some(1.0), false)).is_none());
    }

    #[test]
    fn a_fast_descent_is_worse_the_lower_it_is() {
        assert_eq!(moving(5_000.0, 120.0, -100.0).danger(), Level::Good);
        assert_eq!(moving(1_000.0, 120.0, -100.0).danger(), Level::Warning);
        assert_eq!(moving(300.0, 120.0, -100.0).danger(), Level::Danger);
        assert_eq!(moving(3.0, 2.0, -2.0).danger(), Level::Good);
        assert_eq!(moving(50.0, 120.0, 100.0).danger(), Level::Good);
        assert_eq!(moving(50.0, 120.0, 100.0).time_to_ground(), None);
    }

    #[test]
    fn the_path_follows_the_movement() {
        assert_eq!(moving(100.0, 0.2, 0.0).path_angle(), None);
        let climbing = moving(100.0, 138.8, 103.4).path_angle();
        assert!(climbing.is_some_and(|angle| (angle - 48.2).abs() < 0.1));
        assert_eq!(moving(100.0, 50.0, -50.0).path_angle(), Some(-90.0));
    }

    #[test]
    fn quantum_height_counts_down_near_a_planet() {
        let at = |sea_level| {
            let flight = Flight {
                sea_level,
                ..moving(500.0, 100.0, 90.0)
            };
            flight.quantum_hint()
        };
        assert_eq!(at(Some(7_800.0)).as_deref(), Some("Quantum in 3.2 km"));
        assert_eq!(at(Some(10_990.0)).as_deref(), Some("Quantum in 0.1 km"));
        assert_eq!(
            at(Some(11_000.0)).as_deref(),
            Some("Quantum height reached")
        );
        assert_eq!(at(None), None);
    }

    #[test]
    fn gear_is_asked_for_only_when_landing() {
        assert!(moving(80.0, 30.0, -5.0).needs_gear());
        assert!(!moving(80.0, 300.0, -5.0).needs_gear());
        assert!(!moving(80.0, 30.0, 5.0).needs_gear());
        assert!(!moving(900.0, 30.0, -5.0).needs_gear());
    }
}
