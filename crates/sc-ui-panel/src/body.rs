//! A figure seen from behind, wearing what the player wears.

use egui::{pos2, vec2, Color32, Rect, Sense, StrokeKind, Ui};

use crate::{
    stroke,
    style::{accent, glide},
    AMBER, CARD, DIM, EDGE, TEXT, TRACK,
};

pub type Armour = [(&'static str, Option<&'static str>); 6];

const HEIGHT: f32 = 184.0;

fn worn(armour: &Armour, part: &str) -> Option<&'static str> {
    armour
        .iter()
        .find(|(name, _)| *name == part)
        .and_then(|(_, worn)| *worn)
}

fn is_armoured(armour: &Armour) -> bool {
    ["Torso", "Arms", "Legs"]
        .iter()
        .any(|part| worn(armour, part).is_some())
}

/// The armour in a few words, and whether something is missing.
pub fn summary(armour: &Armour) -> (String, bool) {
    if !is_armoured(armour) {
        return ("None".to_owned(), false);
    }
    let missing: Vec<_> = ["Helmet", "Torso", "Arms", "Legs", "Undersuit"]
        .into_iter()
        .filter(|part| worn(armour, part).is_none())
        .map(str::to_lowercase)
        .collect();
    if !missing.is_empty() {
        return (format!("Missing: {}", missing.join(", ")), true);
    }
    let torso = worn(armour, "Torso");
    let same = ["Arms", "Legs"]
        .iter()
        .all(|part| worn(armour, part) == torso);
    let weight = torso.filter(|_| same).unwrap_or("Mixed");
    match worn(armour, "Helmet") {
        Some("On belt") => (format!("{weight}, helmet on belt"), false),
        Some("In hand") => (format!("{weight}, helmet in hand"), false),
        _ => (weight.to_owned(), false),
    }
}

pub fn body(ui: &mut Ui, armour: &Armour) {
    let (space, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEIGHT), Sense::hover());
    let unit = HEIGHT / 100.0;
    let at = |x: f32, y: f32| pos2(space.center().x + x * unit, space.top() + y * unit);
    let missing = if is_armoured(armour) { AMBER } else { EDGE };
    let skin = match worn(armour, "Undersuit") {
        Some(_) => DIM.gamma_multiply(0.35),
        None => TRACK,
    };

    // Heavier armour is more solid. The fill fades in and out as pieces change.
    let look = |part: &str| -> (Color32, Color32) {
        let solid = match worn(armour, part) {
            Some("Light") => 0.3,
            Some("Medium") => 0.5,
            Some("On belt" | "In hand") | None => 0.0,
            Some(_) => 0.75,
        };
        let solid = glide(ui, part, solid);
        let fill = skin.lerp_to_gamma(accent(), solid);
        let edge = match worn(armour, part) {
            None => missing,
            Some("On belt" | "In hand") => DIM,
            Some(_) => accent(),
        };
        (fill, edge)
    };
    let painter = ui.painter();
    let plate = |(left, top, right, bottom): (f32, f32, f32, f32), round: f32, part: &str| {
        let (fill, edge) = look(part);
        let rect = Rect::from_min_max(at(left, top), at(right, bottom));
        let line = stroke(2.0, edge);
        painter.rect(rect, round * unit, fill, line, StrokeKind::Inside);
    };

    painter.circle_filled(at(0.0, 52.0), 44.0 * unit, accent().gamma_multiply(0.04));
    plate((-23.0, 22.0, -15.0, 40.0), 3.5, "Arms");
    plate((-22.5, 41.0, -16.0, 59.0), 3.0, "Arms");
    plate((15.0, 22.0, 23.0, 40.0), 3.5, "Arms");
    plate((16.0, 41.0, 22.5, 59.0), 3.0, "Arms");
    plate((-11.5, 56.0, -1.0, 76.0), 3.0, "Legs");
    plate((-10.5, 77.0, -2.0, 98.0), 2.5, "Legs");
    plate((1.0, 56.0, 11.5, 76.0), 3.0, "Legs");
    plate((2.0, 77.0, 10.5, 98.0), 2.5, "Legs");
    plate((-14.0, 20.0, 14.0, 54.0), 5.0, "Torso");
    if worn(armour, "Backpack").is_some() {
        let rect = Rect::from_min_max(at(-9.0, 24.0), at(9.0, 46.0));
        let line = stroke(2.0, accent());
        painter.rect(rect, 3.0 * unit, CARD, line, StrokeKind::Inside);
        painter.hline(at(-9.0, 0.0).x..=at(9.0, 0.0).x, at(0.0, 31.0).y, line);
    }

    let (fill, edge) = look("Helmet");
    painter.circle(at(0.0, 10.0), 8.0 * unit, fill, stroke(2.0, edge));
    let spare = match worn(armour, "Helmet") {
        Some("On belt") => at(15.0, 54.0),
        Some("In hand") => at(-19.5, 63.0),
        _ => return,
    };
    let fill = CARD.lerp_to_gamma(accent(), 0.75);
    painter.circle(spare, 6.0 * unit, fill, stroke(2.5, TEXT));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wearing(helmet: Option<&'static str>, arms: Option<&'static str>) -> Armour {
        let heavy = Some("Heavy");
        [
            ("Helmet", helmet),
            ("Torso", heavy),
            ("Arms", arms),
            ("Legs", heavy),
            ("Undersuit", Some("Worn")),
            ("Backpack", None),
        ]
    }

    #[test]
    fn the_summary_names_what_matters() {
        let heavy = Some("Heavy");
        let is = |armour, words: &str, missing| {
            assert_eq!(summary(&armour), (words.to_owned(), missing));
        };
        is(wearing(heavy, heavy), "Heavy", false);
        is(wearing(heavy, Some("Light")), "Mixed", false);
        is(wearing(None, None), "Missing: helmet, arms", true);
        is(
            wearing(Some("On belt"), heavy),
            "Heavy, helmet on belt",
            false,
        );
        let clothes = wearing(None, None).map(|(part, _)| (part, None));
        is(clothes, "None", false);
    }
}
