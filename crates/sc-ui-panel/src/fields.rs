//! Reading catalogue fields from a frame.

use sc_field_catalog::{field, format, FieldDef, Surface, Value, NO_DATA};
use sc_telemetry_proto::v1::{ActorCrewRole, TelemetryStreamResponse as Frame, VehicleMasterMode};

fn def(id: &str) -> &'static FieldDef {
    field(id).unwrap_or_else(|| panic!("the SDK has no field '{id}'"))
}

fn read<'a>(frame: &'a Frame, id: &str) -> Option<Value<'a>> {
    let value = def(id).read(frame)?;
    // The game sends 0 for a tank that isn't empty while the engines are off, and to turrets
    // and other crew seats.
    let unknown = || {
        let engines_off = def("pwr_engines").read(frame) == Some(Value::Bool(false));
        engines_off || is_crew(frame)
    };
    if id == "h2_fuel" && value == Value::F32(0.0) && unknown() {
        return None;
    }
    Some(value)
}

/// Whether the player has a seat in the ship other than the pilot's.
pub fn is_crew(frame: &Frame) -> bool {
    let state = frame.actor.as_ref().and_then(|actor| actor.state.as_ref());
    state.is_some_and(|state| {
        matches!(
            state.crew_role(),
            ActorCrewRole::Gunner | ActorCrewRole::Crew
        )
    })
}

/// Display text for a field, or a dash when the game sends no data for it.
pub fn text(frame: &Frame, id: &str) -> String {
    // The game sends m/s, which the catalogue would turn into km/h.
    if id == "speed" {
        return number(frame, id).map_or(NO_DATA.to_owned(), |speed| format!("{speed:.0} m/s"));
    }
    let def = def(id);
    read(frame, id).map_or(NO_DATA.to_owned(), |v| format(def, v, Surface::Title))
}

pub fn number(frame: &Frame, id: &str) -> Option<f64> {
    match read(frame, id)? {
        Value::F32(v) => Some(v.into()),
        Value::I32(v) => Some(v.into()),
        Value::I64(v) => Some(v as f64),
        Value::U32(v) => Some(v.into()),
        Value::Gauge { current, .. } => Some(current.into()),
        _ => None,
    }
}

pub fn is_on(frame: &Frame, id: &str) -> bool {
    matches!(read(frame, id), Some(Value::Bool(true)))
}

/// The ship's flight mode, and whether it has finished switching to it.
pub fn flight_mode(frame: &Frame) -> Option<(VehicleMasterMode, bool)> {
    let state = frame.vehicle.as_ref()?.state.as_ref()?;
    let mode = state.master_mode.as_ref()?;
    Some((mode.mode(), mode.spooled))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Good,
    Warning,
    Danger,
}

/// How full a field is (0 to 1), and how worried to be, using the SDK's own limits.
pub fn fill(frame: &Frame, id: &str) -> Option<(f32, Level)> {
    let def = def(id);
    let (current, ratio) = match read(frame, id)? {
        Value::Gauge { current, max } if max > 0.0 => (current, current / max),
        Value::F32(v) => (v, v),
        _ => return None,
    };
    let shown = f64::from(current) * def.transform.map_or(1.0, |t| t.multiply);
    let below = |limit: Option<f64>| limit.is_some_and(|limit| shown <= limit);
    let level = if below(def.low.danger) || below(def.low.critical) {
        Level::Danger
    } else if below(def.low.warning) {
        Level::Warning
    } else {
        Level::Good
    };
    Some((ratio.clamp(0.0, 1.0), level))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sc_telemetry_proto::v1::*;

    fn ship(hydrogen_fuel: f32, engines: bool) -> Frame {
        let instruments = VehicleFlightInstruments {
            speed: 212.4,
            hydrogen_fuel,
            ..Default::default()
        };
        let state = VehicleState {
            flight: Some(VehicleFlight {
                instruments: Some(instruments),
                ..Default::default()
            }),
            power: Some(VehiclePowerState {
                engines,
                ..Default::default()
            }),
            ..Default::default()
        };
        Frame {
            vehicle: Some(VehicleFrame { state: Some(state) }),
            ..Default::default()
        }
    }

    #[test]
    fn zero_hydrogen_counts_only_for_a_pilot_with_the_engines_on() {
        let off = ship(0.0, false);
        assert_eq!(text(&off, "h2_fuel"), NO_DATA);
        assert_eq!(fill(&off, "h2_fuel"), None);

        let empty = ship(0.0, true);
        assert_eq!(text(&empty, "h2_fuel"), "0%");
        assert_eq!(fill(&empty, "h2_fuel"), Some((0.0, Level::Danger)));

        assert_eq!(text(&ship(0.96, false), "h2_fuel"), "96%");

        let mut turret = empty.clone();
        turret.actor = Some(ActorFrame {
            state: Some(ActorState {
                crew_role: ActorCrewRole::Gunner as i32,
                ..Default::default()
            }),
            ..Default::default()
        });
        assert_eq!(text(&turret, "h2_fuel"), NO_DATA);
    }

    #[test]
    fn flight_mode_is_read_only_when_the_ship_has_one() {
        let mut frame = ship(1.0, true);
        assert_eq!(flight_mode(&frame), None);
        let state = frame.vehicle.as_mut().and_then(|v| v.state.as_mut());
        state.expect("a ship").master_mode = Some(VehicleMasterModeState {
            mode: VehicleMasterMode::Navigation as i32,
            spooled: false,
        });
        assert_eq!(
            flight_mode(&frame),
            Some((VehicleMasterMode::Navigation, false))
        );
    }

    #[test]
    fn speed_is_in_metres_per_second() {
        assert_eq!(text(&ship(1.0, true), "speed"), "212 m/s");
        assert_eq!(text(&Frame::default(), "speed"), NO_DATA);
    }
}
