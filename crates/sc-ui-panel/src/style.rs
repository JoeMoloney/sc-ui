//! Colours, icons and movement.

use std::{cell::Cell, time::Duration};

use egui::{Color32, Context, Id, Ui};
use egui_phosphor::regular as icons;
use sc_telemetry_proto::v1::TelemetryStreamResponse as Frame;

use crate::{fields::Level, health::Quality, AMBER, RED};

const CYAN: Color32 = Color32::from_rgb(64, 208, 232);
const GREEN: Color32 = Color32::from_rgb(92, 220, 132);
const BLUE: Color32 = Color32::from_rgb(92, 164, 255);
const LIME: Color32 = Color32::from_rgb(190, 220, 96);
pub const VIOLET: Color32 = Color32::from_rgb(172, 142, 255);

thread_local! {
    static ACCENT: Cell<Color32> = const { Cell::new(CYAN) };
}

/// The panel's main colour: that of the ship's maker, or cyan on foot.
pub fn accent() -> Color32 {
    ACCENT.get()
}

/// Call before drawing. Blends over from the last colour.
pub fn follow_ship(ctx: &Context, frame: Option<&Frame>) {
    let ship = frame.and_then(|f| f.vehicle.as_ref()?.state.as_ref());
    let to = ship.map_or(CYAN, |ship| maker_color(&ship.class_name));
    let blend = |name: &str, to: u8| {
        let id = Id::new(("accent", name));
        ctx.animate_value_with_time(id, to.into(), 1.2).round() as u8
    };
    ACCENT.set(Color32::from_rgb(
        blend("r", to.r()),
        blend("g", to.g()),
        blend("b", to.b()),
    ));
}

/// Our own choice for each maker, away from the amber and red of warnings. Ship names such as
/// `ARGO_MOLE` start with the maker.
fn maker_color(class: &str) -> Color32 {
    let (r, g, b) = match class.split('_').next().unwrap_or("") {
        "AEGS" => (150, 165, 240),
        "ANVL" => (140, 205, 112),
        "ARGO" => (72, 226, 186),
        "BANU" => (236, 160, 236),
        "CNOU" => (200, 152, 255),
        "CRUS" => (120, 204, 255),
        "DRAK" => (206, 222, 84),
        "ESPR" => (226, 132, 220),
        "GAMA" => (72, 232, 140),
        "KRIG" => (170, 200, 224),
        "MISC" => (112, 224, 164),
        "MRAI" => (255, 134, 204),
        "ORIG" => (226, 232, 242),
        "RSI" => (104, 168, 255),
        "TMBL" => (176, 196, 116),
        "VNCL" => (190, 116, 255),
        "XIAN" | "XNAA" => (120, 240, 204),
        _ => return CYAN,
    };
    Color32::from_rgb(r, g, b)
}

/// The colour of a reading: its own while all is well, and the same warnings for all.
pub fn ink(id: &str, level: Level) -> Color32 {
    match (level, id) {
        (Level::Danger, _) => RED,
        (Level::Warning, _) => AMBER,
        (_, "health") => GREEN,
        (_, "oxygen" | "thirst") => BLUE,
        (_, "hunger") => LIME,
        (_, "qt_fuel" | "qt_spool" | "qt_calib") => VIOLET,
        _ => accent(),
    }
}

/// Red through amber to green.
pub fn blend(quality: Quality) -> Color32 {
    let at = quality.0.clamp(0.0, 1.0) * 2.0;
    if at < 1.0 {
        RED.lerp_to_gamma(AMBER, at)
    } else {
        AMBER.lerp_to_gamma(GREEN, at - 1.0)
    }
}

/// The icon for a card, a reading or a label.
pub fn icon(name: &str) -> Option<&'static str> {
    Some(match name {
        "LOCATION" => icons::MAP_PIN,
        "HANGAR QUEUE" => icons::WAREHOUSE,
        "CONTRACT" => icons::CLIPBOARD_TEXT,
        "server" => icons::HARD_DRIVES,
        "SHIP" => icons::ROCKET,
        "QUANTUM TRAVEL" => icons::PLANET,
        "FLIGHT" => icons::COMPASS,
        "PILOT" | "VITALS" => icons::HEARTBEAT,
        "LOADOUT" => icons::BACKPACK,
        "health" => icons::FIRST_AID,
        "oxygen" | "Air" => icons::WIND,
        "hunger" => icons::FORK_KNIFE,
        "thirst" => icons::DROP,
        "h2_fuel" => icons::FLAME,
        "qt_fuel" => icons::ATOM,
        "hull" => icons::WRENCH,
        "Outside" => icons::THERMOMETER,
        "Gravity" => icons::ARROW_LINE_DOWN,
        "Pressure" => icons::GAUGE,
        "Heart rate" => icons::HEART,
        "Weapons and tools" => icons::CROSSHAIR,
        "Equipped magazines" => icons::STACK,
        "Pens" => icons::SYRINGE,
        "Armour" => icons::SHIELD,
        _ => return None,
    })
}

pub fn install_icons(ctx: &Context) {
    let mut fonts = egui::FontDefinitions::default();
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    ctx.set_fonts(fonts);
}

/// Draws again soon enough for smooth movement. Without this limit, egui would redraw as often as
/// the screen allows, which takes a whole processor core.
pub fn keep_moving(ctx: &Context) {
    ctx.request_repaint_after(Duration::from_millis(33));
}

/// Moves smoothly to each new value.
pub fn glide(ui: &Ui, id: &str, value: f32) -> f32 {
    let now = ui.input(|input| input.time);
    let id = Id::new(("glide", id));
    let shown = ui.ctx().data_mut(|data| {
        let (last, time) = data.get_temp::<(f32, f64)>(id).unwrap_or((value, now));
        let shown = approach(last, value, (now - time) as f32);
        data.insert_temp(id, (shown, now));
        shown
    });
    if shown != value {
        keep_moving(ui.ctx());
    }
    shown
}

/// Slow drifts, such as growing hunger, are too small to see and need no movement.
fn approach(from: f32, to: f32, seconds: f32) -> f32 {
    let left = (to - from) * (-seconds * 6.0).exp();
    if left.abs() < 0.002 {
        to
    } else {
        to - left
    }
}

/// Swings between 0 and 1 while something needs attention, faster in danger. Still at 1 otherwise.
pub fn attention(ui: &Ui, level: Level) -> f32 {
    let per_second = match level {
        Level::Good => return 1.0,
        Level::Warning => 0.5,
        Level::Danger => 1.4,
    };
    keep_moving(ui.ctx());
    let turns = ui.input(|input| input.time) * per_second;
    (0.5 + 0.5 * (turns * std::f64::consts::TAU).cos()) as f32
}

/// How far a card has arrived, from 0 when it first shows to 1.
pub fn arrival(ui: &Ui, card: &str) -> f32 {
    let now = ui.input(|input| input.time);
    let pass = ui.ctx().cumulative_pass_nr();
    let id = Id::new(("card", card));
    let shown_since = ui.ctx().data_mut(|data| {
        let (since, last_pass) = data.get_temp::<(f64, u64)>(id).unwrap_or((now, pass));
        let since = if pass - last_pass > 2 { now } else { since };
        data.insert_temp(id, (since, pass));
        since
    });
    let along = ((now - shown_since) / 0.45).clamp(0.0, 1.0) as f32;
    if along < 1.0 {
        keep_moving(ui.ctx());
    }
    1.0 - (1.0 - along).powi(3)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ships_take_their_makers_colour() {
        assert_ne!(maker_color("ARGO_MOLE"), CYAN);
        assert_ne!(maker_color("ARGO_MOLE"), maker_color("RSI_Zeus_CL"));
        assert_eq!(maker_color("NEW_Ship"), CYAN);
        assert_eq!(maker_color(""), CYAN);
    }

    #[test]
    fn readings_glide_and_then_rest() {
        let halfway = approach(0.0, 1.0, 0.1);
        assert!(halfway > 0.3 && halfway < 0.6);
        assert_eq!(approach(0.0, 1.0, 2.0), 1.0);
        assert_eq!(approach(0.5, 0.5001, 0.0), 0.5001);
    }

    #[test]
    fn warnings_look_the_same_everywhere() {
        for id in ["health", "hunger", "qt_fuel", "hull"] {
            assert_eq!(ink(id, Level::Warning), AMBER);
            assert_eq!(ink(id, Level::Danger), RED);
        }
    }
}
