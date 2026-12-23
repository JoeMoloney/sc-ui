//! Follows what the player carries through the game's log, as the telemetry says nothing about it.
//!
//! The log records items arriving in a slot, being put away and being placed somewhere. It
//! names no item when worn gear is dropped from the inventory screen, so that stays listed until it
//! is picked up again or something else takes its slot.

use crate::log::between;

#[derive(Debug, PartialEq)]
struct Item {
    id: String,
    /// The game's own name, such as `volt_rifle_energy_01_mag`.
    class: String,
    slot: String,
}

#[derive(Default)]
pub struct Loadout {
    items: Vec<Item>,
}

#[derive(Debug, PartialEq)]
pub struct Weapon {
    pub name: String,
    pub in_hand: bool,
}

impl Loadout {
    pub fn line(&mut self, line: &str) {
        if line.contains("<AttachmentReceived>") {
            self.attached(line);
        } else if let Some(id) = left_the_body(line) {
            self.remove(id);
        }
    }

    fn remove(&mut self, id: &str) {
        let Some(at) = self.items.iter().position(|item| item.id == id) else {
            return;
        };
        let slot = self.items.remove(at).slot;
        // What the armour held goes with it. Anything that moves to new armour is logged again.
        let held: &[&str] = match slot.as_str() {
            "Armor_Torso" => &["magazine_attach_"],
            "Armor_Legs" => &["medPen_attach_", "oxyPen_attach_"],
            "backpack" => &["wep_stocked_"],
            _ => &[],
        };
        self.items
            .retain(|item| !held.iter().any(|start| item.slot.starts_with(start)));
    }

    fn attached(&mut self, line: &str) {
        // `Attachment[name with id, class, id] Status[persistent] Port[slot]`
        let Some(mut about) = between(line, "Attachment[", "]").map(|about| about.split(", "))
        else {
            return;
        };
        let (Some(class), Some(id)) = (about.nth(1), about.next()) else {
            return;
        };
        let Some(slot) = between(line, "Port[", "]") else {
            return;
        };
        // Stands in while the real item loads.
        if class == "Default" {
            return;
        }
        // Every new body starts with this one, and then lists all it carries.
        if slot == "Body_ItemPort" {
            self.items.clear();
        }
        self.items.retain(|item| item.id != id);
        if is_followed(slot) {
            self.items.retain(|item| item.slot != slot);
            self.items.push(Item {
                id: id.to_owned(),
                class: class.to_owned(),
                slot: slot.to_owned(),
            });
        }
    }

    pub fn is_known(&self) -> bool {
        !self.items.is_empty()
    }

    /// Weapons and tools, the one in hand first.
    pub fn weapons(&self) -> Vec<Weapon> {
        let mut weapons: Vec<_> = self
            .items
            .iter()
            .filter(|item| !item.class.ends_with("_mag"))
            .filter_map(|item| {
                let in_hand = item.slot.starts_with(HAND);
                let holstered = item.slot.starts_with("wep_") || item.slot.starts_with(TOOL);
                (holstered || in_hand && kind(&item.class).is_some()).then(|| Weapon {
                    name: weapon_name(&item.class),
                    in_hand,
                })
            })
            .collect();
        weapons.sort_by_key(|weapon| !weapon.in_hand);
        weapons
    }

    /// Magazines on the armour, by the weapon they fit. They may be partly used, and the log
    /// gives the number in the backpack only when one is put there.
    pub fn magazines(&self) -> Vec<(String, usize)> {
        self.count("magazine_attach_", |class| {
            weapon_name(class.trim_end_matches("_mag"))
        })
    }

    pub fn pens(&self) -> Vec<(String, usize)> {
        // The slots are named after pens too, but any pen fits in any of them.
        let mut pens = self.count("medPen_attach_", pen_name);
        for (name, more) in self.count("oxyPen_attach_", pen_name) {
            match pens.iter_mut().find(|(known, _)| *known == name) {
                Some((_, count)) => *count += more,
                None => pens.push((name, more)),
            }
        }
        pens
    }

    /// Each part of the body, with the weight of its armour or `None` when it has none. A helmet
    /// that is off but at hand says where it is instead.
    pub fn armour(&self) -> [(&'static str, Option<&'static str>); 6] {
        ARMOUR.map(|(slot, part)| {
            let worn = self.items.iter().find(|item| item.slot == slot);
            let worn = worn.map(|item| weight(&item.class));
            let carried = || (slot == HELMET).then(|| self.helmet_nearby()).flatten();
            (part, worn.or_else(carried))
        })
    }

    fn helmet_nearby(&self) -> Option<&'static str> {
        let helmets = self.items.iter().filter(|i| i.class.contains("helmet"));
        helmets
            .filter_map(|item| match item.slot.as_str() {
                BELT => Some("On belt"),
                slot if slot.starts_with(HAND) => Some("In hand"),
                _ => None,
            })
            .next()
    }

    fn count(&self, slots: &str, name: impl Fn(&str) -> String) -> Vec<(String, usize)> {
        let mut counts: Vec<(String, usize)> = Vec::new();
        for item in self.items.iter().filter(|i| i.slot.starts_with(slots)) {
            let name = name(&item.class);
            match counts.iter_mut().find(|(known, _)| *known == name) {
                Some((_, count)) => *count += 1,
                None => counts.push((name, 1)),
            }
        }
        counts
    }
}

/// The item that this line says was put away or put down.
fn left_the_body(line: &str) -> Option<&str> {
    // The first two mean the same, but either can appear alone.
    if line.contains("<OnInventoryStoreItem>") {
        // `Entity[name_id - Class(name) - ...`
        Some(between(line, "Entity[", " - ")?.rsplit_once('_')?.1)
    } else if line.contains("<StoreItem>") {
        // `store 'name_id' [id] by ...`
        Some(between(line, " store '", "]")?.rsplit_once('[')?.1)
    } else if line.contains("<[ActorState] Place>") {
        // `placed 'name_id' [id] loosely in environment`, after a `placing` that can be cancelled
        Some(between(line, " placed '", "]")?.rsplit_once('[')?.1)
    } else if line.contains("<Inventory Drop From Container>") {
        between(line, "to ground item [", "]")
    } else {
        None
    }
}

const HAND: &str = "weapon_attach_hand_";
const TOOL: &str = "utility_attach_";
const HELMET: &str = "Armor_Helmet";
const BELT: &str = "helmethook_attach";
const ARMOUR: [(&str, &str); 6] = [
    (HELMET, "Helmet"),
    ("Armor_Torso", "Torso"),
    ("Armor_Arms", "Arms"),
    ("Armor_Legs", "Legs"),
    ("Armor_Undersuit", "Undersuit"),
    ("backpack", "Backpack"),
];

/// Slots on the body. Others, such as `magazine_attach`, are on the items themselves.
fn is_followed(slot: &str) -> bool {
    const STARTS: [&str; 6] = [
        HAND,
        TOOL,
        "wep_",
        "magazine_attach_",
        "medPen_attach_",
        "oxyPen_attach_",
    ];
    ARMOUR.iter().any(|(armour, _)| slot == *armour)
        || slot == BELT
        || STARTS.iter().any(|start| slot.starts_with(start))
}

fn weight(class: &str) -> &'static str {
    let weights = [("light", "Light"), ("medium", "Medium"), ("heavy", "Heavy")];
    // Whole words only: "flightsuit" isn't light.
    let named = |weight: &str| class.split('_').any(|word| word == weight);
    weights
        .into_iter()
        .find(|(word, _)| named(word))
        .map_or("Worn", |(_, name)| name)
}

/// What sort of weapon or tool this is, if it is one.
fn kind(class: &str) -> Option<&'static str> {
    const KINDS: [(&str, &str); 10] = [
        ("medgun", "medgun"),
        ("tractor", "tractor beam"),
        ("multitool", "multi-tool"),
        ("salvage", "salvage tool"),
        ("rifle", "rifle"),
        ("pistol", "pistol"),
        ("smg", "SMG"),
        ("sniper", "sniper rifle"),
        ("shotgun", "shotgun"),
        ("lmg", "LMG"),
    ];
    // A multi-tool can be named after its tractor beam too.
    if class.contains("multitool") {
        return Some("multi-tool");
    }
    KINDS
        .iter()
        .find(|(part, _)| class.contains(part))
        .map(|(_, name)| *name)
}

fn weapon_name(class: &str) -> String {
    let Some(kind) = kind(class) else {
        return class.replace('_', " ");
    };
    let maker = match class.split('_').next().unwrap_or("") {
        "behr" => "Behring",
        "crlf" => "CureLife",
        "gmni" => "Gemini",
        "grin" => "Greycat",
        "klwe" => "Klaus & Werner",
        "ksar" => "Kastak Arms",
        "volt" => "VOLT",
        other => other,
    };
    let ammo = ["energy", "ballistic"]
        .into_iter()
        .find(|ammo| class.contains(ammo) && kind != "multi-tool");
    match ammo {
        Some(ammo) => format!("{maker} {ammo} {kind}"),
        None => format!("{maker} {kind}"),
    }
}

fn pen_name(class: &str) -> String {
    match class {
        "crlf_consumable_healing_01" => "MedPen".to_owned(),
        "crlf_consumable_oxygen_01" => "OxyPen".to_owned(),
        _ => class
            .trim_start_matches("crlf_consumable_")
            .trim_end_matches("_01")
            .replace('_', " "),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn attach(loadout: &mut Loadout, class: &str, id: u32, slot: &str) {
        loadout.line(&format!(
            "<2026-12-23T13:28:49.000Z> [Notice] <AttachmentReceived> Player[Someone] \
             Attachment[{class}_{id}, {class}, {id}] Status[persistent] Port[{slot}] \
             Elapsed[1.0] [Team_CoreGameplayFeatures][Inventory]"
        ));
    }

    const RIFLE: &str = "volt_rifle_energy_01_lumi01";
    const MAG: &str = "volt_rifle_energy_01_mag";
    const PEN: &str = "crlf_consumable_healing_01";
    const HELMET_CLASS: &str = "qrt_utility_heavy_helmet_01_08_01";

    fn equipped() -> Loadout {
        let mut loadout = Loadout::default();
        attach(&mut loadout, "body_01_noMagicPocket", 1, "Body_ItemPort");
        attach(&mut loadout, HELMET_CLASS, 2, HELMET);
        attach(&mut loadout, RIFLE, 3, "wep_stocked_3");
        attach(&mut loadout, MAG, 4, "magazine_attach");
        attach(&mut loadout, MAG, 5, "magazine_attach_1");
        attach(&mut loadout, MAG, 6, "magazine_attach_2");
        attach(&mut loadout, PEN, 7, "medPen_attach_1");
        attach(&mut loadout, PEN, 8, "oxyPen_attach_1");
        loadout
    }

    fn mags(count: usize) -> Vec<(String, usize)> {
        vec![("VOLT energy rifle".to_owned(), count)]
    }

    #[test]
    fn a_new_body_replaces_everything() {
        let mut loadout = equipped();
        assert_eq!(loadout.magazines(), mags(2));
        assert_eq!(loadout.pens(), [("MedPen".to_owned(), 2)]);
        attach(&mut loadout, "body_01_noMagicPocket", 9, "Body_ItemPort");
        assert!(!loadout.is_known());
    }

    #[test]
    fn drawing_moves_the_weapon_to_the_hand() {
        let mut loadout = equipped();
        let is = |in_hand| {
            [Weapon {
                name: "VOLT energy rifle".to_owned(),
                in_hand,
            }]
        };
        assert_eq!(loadout.weapons(), is(false));
        attach(&mut loadout, RIFLE, 3, "weapon_attach_hand_right");
        assert_eq!(loadout.weapons(), is(true));
        attach(&mut loadout, RIFLE, 3, "wep_stocked_3");
        assert_eq!(loadout.weapons(), is(false));
    }

    #[test]
    fn reloading_uses_a_spare_unless_the_old_one_is_kept() {
        let mut loadout = equipped();
        attach(&mut loadout, MAG, 5, "magazine_attach");
        assert_eq!(loadout.magazines(), mags(1));
        attach(&mut loadout, MAG, 4, "magazine_attach_1");
        assert_eq!(loadout.magazines(), mags(2));
    }

    #[test]
    fn stored_and_used_items_are_gone() {
        let mut loadout = equipped();
        loadout.line(
            "<2026-12-23T13:30:12.000Z> [Notice] <OnInventoryStoreItem> \
             Entity[volt_rifle_energy_01_mag_6 - Class(volt_rifle_energy_01_mag) - Context()] \
             Inventory[0:ClientOnly:1]",
        );
        assert_eq!(loadout.magazines(), mags(1));
        attach(&mut loadout, PEN, 7, "weapon_attach_hand_right");
        assert_eq!(loadout.pens(), [("MedPen".to_owned(), 1)]);
        assert_eq!(loadout.weapons().len(), 1);
    }

    #[test]
    fn armour_shows_what_each_part_wears() {
        let mut loadout = equipped();
        let torso = "qrt_utility_heavy_core_01_08_01";
        attach(&mut loadout, torso, 20, "Armor_Torso");
        attach(
            &mut loadout,
            "syfb_flightsuit_suit_01",
            21,
            "Armor_Undersuit",
        );
        let worn = |loadout: &Loadout| loadout.armour().map(|(_, weight)| weight);
        let suit = Some("Worn");
        let heavy = Some("Heavy");
        assert_eq!(worn(&loadout), [heavy, heavy, None, None, suit, None]);

        loadout.line(&format!(
            "<2026-12-23T13:30:12.000Z> [Notice] <StoreItem> Request[59] store '{torso}_20' [20] \
             by 'Someone' [1] To Inventory[INVALID] Class[{torso}] ItemsCount[22]"
        ));
        assert_eq!(worn(&loadout), [heavy, None, None, None, suit, None]);
        assert!(loadout.magazines().is_empty());
        assert_eq!(loadout.pens().len(), 1);
    }

    #[test]
    fn items_put_down_are_gone() {
        let mut loadout = equipped();
        attach(&mut loadout, HELMET_CLASS, 2, "weapon_attach_hand_left");
        let place = |words: &str| {
            format!(
                "<2026-12-23T13:43:27.000Z> [Notice] <[ActorState] Place> [ACTOR STATE]\
                 [CSCActorControlAdditiveStatePlace::DoPlace] 'Someone' [1] {words} \
                 '{HELMET_CLASS}_2' [2] loosely in environment [Team_ActorFeatures][Actor]"
            )
        };
        loadout.line(&place("placing"));
        assert_eq!(loadout.armour()[0], ("Helmet", Some("In hand")));
        loadout.line(&place("placed"));
        assert_eq!(loadout.armour()[0], ("Helmet", None));

        loadout.line(
            "<2026-12-04T20:12:17.000Z> [Notice] <Inventory Drop From Container> Player \
             [Someone] attempt drag and drop to ground item [5] at [] [2] [Team][Inventory]",
        );
        assert_eq!(loadout.magazines(), mags(1));
    }

    #[test]
    fn placeholders_are_ignored() {
        let mut loadout = equipped();
        attach(&mut loadout, "Default", 99, "magazine_attach_2");
        assert_eq!(loadout.magazines(), mags(2));
    }

    #[test]
    fn a_helmet_that_is_off_says_where_it_is() {
        let mut loadout = equipped();
        assert_eq!(loadout.armour()[0], ("Helmet", Some("Heavy")));
        attach(&mut loadout, HELMET_CLASS, 2, "weapon_attach_hand_left");
        assert_eq!(loadout.armour()[0], ("Helmet", Some("In hand")));
        attach(&mut loadout, HELMET_CLASS, 2, BELT);
        assert_eq!(loadout.armour()[0], ("Helmet", Some("On belt")));
        loadout.remove("2");
        assert_eq!(loadout.armour()[0], ("Helmet", None));
    }

    #[test]
    fn names_are_readable() {
        assert_eq!(weapon_name("crlf_medgun_01_red01"), "CureLife medgun");
        assert_eq!(
            weapon_name("grin_multitool_01_default_tractorbeam"),
            "Greycat multi-tool"
        );
        assert_eq!(
            weapon_name("behr_rifle_ballistic_01"),
            "Behring ballistic rifle"
        );
    }
}
