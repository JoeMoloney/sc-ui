//! What the side panel draws. The window and the connection live in the `sc-ui` crate, so
//! `sc-ui ui` can swap this crate for a newer build while the window stays open.

mod body;
pub mod fields;
mod flight;
mod hangar;
mod health;
mod loadout;
mod log;
mod missions;
mod steps;
mod style;
mod survival;

use std::{
    f32::consts::PI,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

pub use egui;
use egui::{
    pos2, vec2, Align, Align2, Color32, CornerRadius, FontId, Layout, Margin, Rect, RichText,
    Sense, Shape, Ui, ViewportCommand,
};
use sc_telemetry_client::{ConnectionStatus, TrackedContract};
use sc_telemetry_proto::v1::{TelemetryStreamResponse as Frame, VehicleMasterMode as Mode};

use fields::{fill, flight_mode, is_on, number, text, Level};
use flight::{flight_card, Flight};
use hangar::Status as QueueStatus;
use health::Health;
use loadout::Loadout;
use log::GameLog;
use steps::{State, Step, Steps};
use style::{accent, arrival, attention, glide, icon, ink, VIOLET};
use survival::{air, Survival};

/// What the window knows about the game at this redraw.
pub struct Game<'a> {
    pub frame: Option<&'a Frame>,
    /// `None` until there is a passphrase to connect with.
    pub status: Option<&'a ConnectionStatus>,
    pub problem: Option<&'a str>,
    /// Kept by the client, as the game sends the details only when they change.
    pub contract: Option<&'a TrackedContract>,
}

/// After changing this trait or [`Game`], raise the number in [`sc_ui_panel_create_v2`], here and
/// in `live_edit.rs`, and restart `sc-ui ui`. A running window then refuses the new shape.
pub trait Panel {
    /// Draws the panel. Returns a passphrase when the player submits one.
    fn draw(&mut self, ctx: &egui::Context, game: &Game) -> Option<String>;
}

pub fn create() -> Box<dyn Panel> {
    Box::new(Dashboard::default())
}

/// The entry point for live editing. Only `sc-ui`, built together with this crate, may call it.
#[no_mangle]
#[allow(improper_ctypes_definitions)]
pub extern "C" fn sc_ui_panel_create_v2() -> Box<dyn Panel> {
    create()
}

const BACKGROUND: Color32 = Color32::from_rgb(5, 9, 14);
const CARD: Color32 = Color32::from_rgb(10, 18, 26);
const EDGE: Color32 = Color32::from_rgb(28, 62, 78);
const TRACK: Color32 = Color32::from_rgb(22, 36, 46);
const TEXT: Color32 = Color32::from_rgb(222, 238, 244);
const DIM: Color32 = Color32::from_rgb(120, 150, 164);
const AMBER: Color32 = Color32::from_rgb(255, 178, 56);
const RED: Color32 = Color32::from_rgb(255, 82, 74);

#[derive(Default)]
struct Dashboard {
    entry: String,
    first_balance: Option<f64>,
    /// Distance at the start of the current jump, for the progress bar.
    jump_length: Option<f64>,
    pulse: Pulse,
    steps: Steps,
    log: GameLog,
    survival: Survival,
    health: Health,
    has_icons: bool,
}

/// Where the heartbeat trace has got to.
#[derive(Default)]
struct Pulse {
    beats: f64,
    /// Smoothed, so the trace doesn't jump when the rate changes.
    bpm: f64,
    last_time: Option<f64>,
}

impl Dashboard {
    fn track_session(&mut self, frame: &Frame) {
        // The game sends 0 while the balance is unknown.
        let balance = number(frame, "uec").filter(|v| *v > 0.0);
        self.first_balance = self.first_balance.or(balance);
        self.jump_length = number(frame, "qt_dist")
            .map(|left| self.jump_length.map_or(left, |longest| longest.max(left)));
    }
}

impl Panel for Dashboard {
    fn draw(&mut self, ctx: &egui::Context, game: &Game) -> Option<String> {
        let mut visuals = egui::Visuals::dark();
        visuals.override_text_color = Some(TEXT);
        ctx.set_visuals(visuals);
        if !self.has_icons {
            style::install_icons(ctx);
            self.has_icons = true;
        }
        style::follow_ship(ctx, game.frame);

        let panel = egui::Frame::new()
            .fill(BACKGROUND)
            .inner_margin(Margin::same(24));
        let mut submitted = None;
        egui::CentralPanel::default().frame(panel).show(ctx, |ui| {
            ui.spacing_mut().item_spacing = vec2(16.0, 12.0);
            if let Some(frame) = game.frame {
                self.health.follow(ui.input(|input| input.time), frame);
            }
            header(ui, game.frame, &self.health);
            egui::ScrollArea::vertical().show(ui, |ui| match game.frame {
                Some(frame) => {
                    self.track_session(frame);
                    self.dashboard(ui, frame, game.contract);
                }
                None if game.status.is_none() => {
                    submitted = self.passphrase_form(ui, game.problem);
                }
                None => waiting(ui, game.status),
            });
        });
        submitted
    }
}

impl Dashboard {
    fn dashboard(&mut self, ui: &mut Ui, frame: &Frame, tracked: Option<&TrackedContract>) {
        // A contract takes the room of the less urgent details.
        let roomy = tracked.is_none();
        self.steps.follow(tracked);
        self.survival.follow(ui.input(|input| input.time), frame);
        server_health(ui, &self.health);
        location(ui, frame, self.earned(frame));
        // The queue takes the place of a card that matters less while waiting.
        self.log.follow();
        let queue = self.log.findings.queue.status(unix_now());
        if let Some(queue) = &queue {
            hangar_queue(ui, queue);
        }
        if let Some(tracked) = tracked {
            let listed = tracked
                .details
                .as_ref()
                .and_then(|details| self.log.findings.missions.steps_of(details));
            // Without the log, show the objectives met so far, newest last.
            let steps = listed.unwrap_or_else(|| {
                let seen = &self.steps.seen;
                seen[seen.len().saturating_sub(3)..].to_vec()
            });
            contract(ui, tracked, &steps);
        }
        if frame.vehicle.is_some() {
            ship(ui, frame);
            let jumping = number(frame, "qt_calib").is_some_and(|ratio| ratio > 0.0);
            let flight = Flight::read(frame).filter(|_| !jumping);
            if let Some(flight) = &flight {
                // Height near the ground changes too fast for the usual redraws.
                ui.ctx().request_repaint_after(Duration::from_millis(100));
                flight_card(ui, flight);
            } else if number(frame, "qt_spool").is_some() && (queue.is_none() || jumping) {
                self.quantum(ui, frame);
            }
            // The flight card needs the room, unless something is wrong with the pilot.
            let unwell = ["health", "oxygen"]
                .iter()
                .any(|id| fill(frame, id).is_some_and(|(_, level)| level != Level::Good));
            if flight.is_none() || roomy || unwell {
                pilot(ui, frame, &self.survival, roomy && flight.is_none());
            }
        } else {
            let trace = if roomy { 120.0 } else { 64.0 };
            on_foot(ui, frame, &self.survival, &mut self.pulse, trace);
            if self.log.findings.loadout.is_known() {
                carried(ui, &self.log.findings.loadout);
            }
        }
    }

    /// The change in balance since the panel opened.
    fn earned(&self, frame: &Frame) -> i64 {
        number(frame, "uec")
            .filter(|v| *v > 0.0)
            .zip(self.first_balance)
            .map_or(0, |(now, first)| (now - first) as i64)
    }

    fn quantum(&self, ui: &mut Ui, frame: &Frame) {
        card(ui, "QUANTUM TRAVEL", |ui| {
            row(
                ui,
                |ui| big(ui, &text(frame, "qt_dest"), 34.0, TEXT),
                |ui| big(ui, &text(frame, "qt_state"), 24.0, VIOLET),
            );
            let left = number(frame, "qt_dist");
            if let (Some(left), Some(total)) = (left, self.jump_length.filter(|t| *t > 0.0)) {
                streaks(ui);
                bar(ui, (1.0 - left / total) as f32, VIOLET, 14.0);
                row(
                    ui,
                    |ui| dim(ui, &format!("{} to go", text(frame, "qt_dist"))),
                    |ui| big(ui, &format!("ETA {}", text(frame, "qt_eta")), 30.0, TEXT),
                );
            } else {
                ui.columns(2, |columns| {
                    meter(&mut columns[0], frame, "qt_spool", "Spool");
                    meter(&mut columns[1], frame, "qt_calib", "Calibration");
                });
            }
        });
    }

    fn passphrase_form(&mut self, ui: &mut Ui, problem: Option<&str>) -> Option<String> {
        let mut submitted = None;
        card(ui, "CONNECT TO THE GAME", |ui| {
            dim(ui, "Paste the Game Telemetry Passphrase from Options > Comms, FOIP, VR & Head Tracking. SC UI doesn't save it.");
            let field = ui.add(
                egui::TextEdit::singleline(&mut self.entry)
                    .password(true)
                    .font(FontId::proportional(24.0))
                    .margin(Margin::same(10))
                    .desired_width(f32::INFINITY),
            );
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let button = egui::Button::new(RichText::new("Connect").size(22.0));
            if ui.add(button).clicked() || enter {
                submitted = Some(std::mem::take(&mut self.entry));
            }
            if let Some(problem) = problem {
                ui.label(RichText::new(problem).size(20.0).color(AMBER));
            }
        });
        submitted
    }
}

fn header(ui: &mut Ui, frame: Option<&Frame>, health: &Health) {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::click_and_drag());
    if response.drag_started() {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
    let painter = ui.painter();
    let middle = rect.center().y;
    let left = pos2(rect.left(), middle);
    let font = FontId::proportional(38.0);
    painter.text(left, Align2::LEFT_CENTER, "SC UI", font, accent());
    let (word, color) = if frame.is_some() {
        ("LIVE", accent())
    } else {
        ("NO DATA", AMBER)
    };
    let status = pos2(rect.right() - 60.0, middle);
    let font = FontId::proportional(20.0);
    let word = painter.text(status, Align2::RIGHT_CENTER, word, font, color);
    let dot = pos2(word.left() - 16.0, middle);
    painter.circle_filled(dot, 10.0, color.gamma_multiply(0.25));
    painter.circle_filled(dot, 5.0, color);
    if let Some(frame) = frame {
        let verdict = health.verdict();
        let lights = [
            ("PC", "fps", verdict.computer),
            ("Ping", "ping", verdict.connection),
            ("Server", "server_fps", verdict.server),
        ];
        let font = FontId::proportional(18.0);
        let mut right = dot.x - 40.0;
        for (name, id, quality) in lights {
            let words = format!("{name} {}", text(frame, id));
            let at = pos2(right, middle);
            let drawn = painter.text(at, Align2::RIGHT_CENTER, words, font.clone(), DIM);
            let light = pos2(drawn.left() - 12.0, middle);
            let ink = quality.map_or(EDGE, style::blend);
            painter.circle_filled(light, 9.0, ink.gamma_multiply(0.25));
            painter.circle_filled(light, 5.0, ink);
            right = light.x - 28.0;
        }
        let crime = number(frame, "crime_stat").filter(|stars| *stars > 0.0);
        if let Some(stars) = crime {
            let words = format!("CRIME STAT {stars}");
            painter.text(pos2(right, middle), Align2::RIGHT_CENTER, words, font, RED);
        }
    }

    let close = Rect::from_center_size(pos2(rect.right() - 18.0, middle), vec2(36.0, 36.0));
    let button = egui::Button::new(RichText::new("X").size(18.0).color(DIM)).frame(false);
    if ui.put(close, button).on_hover_text("Close").clicked() {
        ui.ctx().send_viewport_cmd(ViewportCommand::Close);
    }
}

fn waiting(ui: &mut Ui, status: Option<&ConnectionStatus>) {
    card(ui, "WAITING FOR THE GAME", |ui| {
        dim(
            ui,
            "Start Star Citizen with Game Telemetry turned on. SC UI connects by itself.",
        );
        if let Some(ConnectionStatus::Disconnected {
            last_error: Some(error),
        }) = status
        {
            dim(ui, error);
        }
    });
}

fn server_health(ui: &mut Ui, health: &Health) {
    egui::Frame::new()
        .fill(CARD)
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(20, 5))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let server = icon("server").unwrap_or_default();
                ui.label(RichText::new(server).size(20.0).color(DIM));
                server_line(ui, health);
            });
        });
}

/// The server's frame rate over the last two minutes, newest on the right.
fn server_line(ui: &mut Ui, health: &Health) {
    const SECONDS: f32 = 119.0;
    const FULL: f32 = 18.0;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
    // Room for the dot at the end.
    let rect = rect.shrink(4.0);
    let points: Vec<_> = health
        .reports
        .iter()
        .rev()
        .enumerate()
        .map(|(age, report)| {
            let x = rect.right() - age as f32 / SECONDS * rect.width();
            let height = (report.server_fps / FULL).clamp(0.0, 1.0);
            let at = pos2(x, rect.bottom() - height * rect.height());
            (at, style::blend(health::look(report)))
        })
        .collect();
    let painter = ui.painter();
    for pair in points.windows(2) {
        let [(from, _), (to, ink)] = [pair[1], pair[0]];
        painter.line_segment([from, to], stroke(2.0, ink));
    }
    // The dot shows the server now, and so turns red when the line stops moving.
    if let (Some((newest, _)), Some(now)) = (points.first(), health.verdict().server) {
        painter.circle_filled(*newest, 3.5, style::blend(now));
    }
}

fn location(ui: &mut Ui, frame: &Frame, earned: i64) {
    card(ui, "LOCATION", |ui| {
        row(
            ui,
            |ui| big(ui, &text(frame, "location"), 34.0, TEXT),
            |ui| big(ui, &text(frame, "uec"), 30.0, TEXT),
        );
        let place = format!(
            "{}   |   {}",
            text(frame, "location_system"),
            text(frame, "jurisdiction")
        );
        row(
            ui,
            |ui| {
                dim(ui, &place);
                if is_on(frame, "armistice_zone") {
                    big(ui, "ARMISTICE ZONE", 20.0, accent());
                }
            },
            |ui| match earned {
                0 => {}
                gain if gain > 0 => big(ui, &format!("+{}", grouped(gain)), 22.0, accent()),
                loss => big(ui, &format!("-{}", grouped(-loss)), 22.0, AMBER),
            },
        );
    });
}

fn ship(ui: &mut Ui, frame: &Frame) {
    card(ui, "SHIP", |ui| {
        row(
            ui,
            |ui| big(ui, &text(frame, "veh_name"), 34.0, TEXT),
            |ui| {
                big(ui, &text(frame, "speed"), 34.0, accent());
                mode_badge(ui, frame);
            },
        );
        ui.columns(4, |columns| {
            dial(&mut columns[0], frame, "h2_fuel", "Hydrogen");
            dial(&mut columns[1], frame, "qt_fuel", "Quantum");
            dial(&mut columns[2], frame, "hull", "Hull");
            shields(&mut columns[3], frame);
        });
    });
}

fn carried(ui: &mut Ui, loadout: &Loadout) {
    fn counts(ui: &mut Ui, label: &str, counts: &[(String, usize)]) {
        ui.spacing_mut().item_spacing.y = 4.0;
        caption(ui, label);
        if counts.is_empty() {
            big(ui, "None", 22.0, AMBER);
        }
        for (name, count) in counts {
            big(ui, &format!("{count} x {name}"), 22.0, TEXT);
        }
    }
    card(ui, "LOADOUT", |ui| {
        let armour = loadout.armour();
        ui.columns(4, |columns| {
            body::body(&mut columns[0], &armour);
            let ui = &mut columns[1];
            ui.spacing_mut().item_spacing.y = 4.0;
            caption(ui, "Weapons and tools");
            for weapon in loadout.weapons() {
                if weapon.in_hand {
                    big(ui, &format!("{} (in hand)", weapon.name), 22.0, accent());
                } else {
                    big(ui, &weapon.name, 22.0, TEXT);
                }
            }
            counts(&mut columns[2], "Equipped magazines", &loadout.magazines());
            counts(&mut columns[3], "Pens", &loadout.pens());
            let ui = &mut columns[2];
            ui.add_space(12.0);
            caption(ui, "Armour");
            let (words, missing) = body::summary(&armour);
            big(ui, &words, 22.0, if missing { AMBER } else { TEXT });
        });
    });
}

fn heart(ui: &mut Ui, frame: &Frame, pulse: &mut Pulse, height: f32) {
    // The trace needs smoother motion than the rest of the panel.
    style::keep_moving(ui.ctx());
    let now = ui.input(|input| input.time);
    let bpm = number(frame, "heart_rate").unwrap_or(0.0);
    // A long gap means the trace was off screen: carry on from where it was.
    let elapsed = pulse.last_time.map_or(0.0, |last| (now - last).min(0.5));
    pulse.last_time = Some(now);
    if pulse.bpm == 0.0 {
        pulse.bpm = bpm;
    }
    pulse.bpm += (bpm - pulse.bpm) * elapsed.min(1.0);
    pulse.beats += pulse.bpm / 60.0 * elapsed;

    // Turns red as the pulse climbs.
    let strain = ((pulse.bpm - 100.0) / 60.0).clamp(0.0, 1.0) as f32;
    let ink = accent().lerp_to_gamma(RED, strain);
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(170.0, height), Sense::hover());
        let since_beat = (pulse.beats - 0.35).rem_euclid(1.0) as f32;
        let size = 28.0 + 9.0 * (-since_beat * 7.0).exp();
        let at = rect.left_center() + vec2(18.0, 0.0);
        let heart = icon("Heart rate").unwrap_or_default();
        let font = FontId::proportional(size);
        ui.painter()
            .text(at, Align2::CENTER_CENTER, heart, font, ink);
        let rate = text(frame, "heart_rate");
        let font = FontId::proportional(28.0);
        let at = rect.left_center() + vec2(44.0, 0.0);
        ui.painter().text(at, Align2::LEFT_CENTER, rate, font, TEXT);
        heartbeat(ui, pulse, height, ink);
    });
}

fn on_foot(ui: &mut Ui, frame: &Frame, survival: &Survival, pulse: &mut Pulse, trace: f32) {
    card(ui, "VITALS", |ui| {
        ui.columns(4, |columns| {
            dial(&mut columns[0], frame, "health", "Health");
            dial(&mut columns[1], frame, "oxygen", &survival.oxygen());
            dial(&mut columns[2], frame, "hunger", &survival.food());
            dial(&mut columns[3], frame, "thirst", &survival.water());
        });
        heart(ui, frame, pulse, trace);
        ui.columns(4, |columns| {
            let (words, ink) = air(frame)
                .map_or((sc_field_catalog::NO_DATA, DIM), |(words, level)| {
                    (words, color(level))
                });
            let ui = &mut columns[0];
            ui.spacing_mut().item_spacing.y = 4.0;
            caption(ui, "Air");
            big(ui, words, 24.0, ink);
            stat(&mut columns[1], "Outside", &text(frame, "ext_temp"));
            stat(&mut columns[2], "Gravity", &text(frame, "gravity"));
            stat(&mut columns[3], "Pressure", &text(frame, "pressure"));
        });
    });
}

/// Stars rushing past during a jump.
fn streaks(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 58.0), Sense::hover());
    style::keep_moving(ui.ctx());
    let now = ui.input(|input| input.time);
    let painter = ui.painter_at(rect);
    for star in 0..54 {
        // Fixed but scattered: multiples of irrational numbers never line up.
        let scatter = |by: f64| (f64::from(star) * by).fract();
        let near = scatter(0.754_877_666);
        let length = 40.0 + 170.0 * near as f32;
        let along = (scatter(0.618_033_989) + now * (0.5 + 1.3 * near)).fract() as f32;
        let x = rect.right() - along * (rect.width() + length);
        let y = rect.top() + rect.height() * scatter(0.569_840_291) as f32;
        let ink = VIOLET.lerp_to_gamma(TEXT, near as f32 * 0.7);
        let ink = ink.gamma_multiply(0.15 + 0.6 * near as f32);
        painter.hline(x..=x + length, y, stroke(1.0 + 1.5 * near as f32, ink));
    }
}

/// The last six seconds of heartbeat, drawn from the rate. The game sends no real trace.
fn heartbeat(ui: &mut Ui, pulse: &Pulse, height: f32, ink: Color32) {
    const SECONDS: f64 = 6.0;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let painter = ui.painter();
    for i in 1..4 {
        let y = rect.top() + rect.height() * i as f32 / 4.0;
        painter.hline(rect.x_range(), y, stroke(1.0, TRACK));
    }
    let steps = rect.width() as usize;
    let points: Vec<_> = (0..=steps)
        .map(|i| {
            let along = i as f64 / steps.max(1) as f64;
            let beat = pulse.beats - (1.0 - along) * SECONDS * pulse.bpm / 60.0;
            let height = beat_height(beat.rem_euclid(1.0) as f32);
            pos2(
                rect.left() + rect.width() * along as f32,
                rect.top() + rect.height() * (0.7 - 0.6 * height),
            )
        })
        .collect();
    let tip = points[steps];
    painter.add(Shape::line(
        points.clone(),
        stroke(8.0, ink.gamma_multiply(0.15)),
    ));
    painter.add(Shape::line(points, stroke(2.5, ink)));
    painter.circle_filled(tip, 5.0, TEXT);
}

/// The shape of one beat, from 0 to 1 through it: small bump, sharp spike, rounded bump.
fn beat_height(at: f32) -> f32 {
    let bump = |center: f32, width: f32, size: f32| {
        let offset = (at - center) / width;
        size * (-offset * offset).exp()
    };
    bump(0.2, 0.035, 0.12) - bump(0.31, 0.014, 0.14) + bump(0.35, 0.016, 1.0)
        - bump(0.39, 0.016, 0.28)
        + bump(0.6, 0.06, 0.22)
}

fn hangar_queue(ui: &mut Ui, queue: &QueueStatus) {
    card(ui, "HANGAR QUEUE", |ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        let (waited, place, estimate) = match queue {
            QueueStatus::Ready { waited } => {
                row(
                    ui,
                    |ui| big(ui, "Hangar ready", 30.0, accent()),
                    |ui| dim(ui, &format!("Waited {}", clock(*waited))),
                );
                bar(ui, 1.0, accent(), 10.0);
                return;
            }
            QueueStatus::Waiting {
                waited,
                place,
                estimate,
            } => (*waited, place, estimate),
        };
        row(
            ui,
            |ui| {
                big(ui, &format!("Waiting {}", clock(waited)), 30.0, TEXT);
                if let Some(place) = place {
                    dim(ui, &format!("Place {place}"));
                }
                // Waits often run a little over, so only a long one is worth another call.
                if estimate.is_some_and(|most| waited > most * 2.0) {
                    big(ui, "Try calling ATC again", 20.0, AMBER);
                }
            },
            |ui| match estimate {
                Some(most) if waited <= *most => {
                    dim(ui, &format!("estimated {}", clock(*most)));
                    big(
                        ui,
                        &format!("{} left", clock(most - waited)),
                        26.0,
                        accent(),
                    );
                }
                Some(most) => {
                    let over = format!("{} over the estimate", clock(waited - most));
                    big(ui, &over, 24.0, AMBER);
                }
                None => dim(ui, "No estimate"),
            },
        );
        if let Some(most) = estimate.filter(|most| *most > 0.0) {
            let ink = if waited > most { AMBER } else { accent() };
            bar(ui, (waited / most) as f32, ink, 10.0);
        }
    });
}

fn clock(seconds: f64) -> String {
    let seconds = seconds.max(0.0) as i64;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

fn contract(ui: &mut Ui, tracked: &TrackedContract, steps: &[Step]) {
    card(ui, "CONTRACT", |ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        let Some(details) = &tracked.details else {
            dim(ui, "Waiting for the details");
            return;
        };
        big(ui, &details.title, 30.0, TEXT);
        objectives(ui, steps);
        let total = details.objectives_total;
        let done = details.objectives_completed.min(total);
        row(
            ui,
            |ui| {
                pips(ui, done, total);
                let progress = format!("{done} of {total} objectives");
                let giver = Some(details.giver_name.clone()).filter(|name| !name.is_empty());
                let parts: Vec<_> = [Some(progress), not_shown(steps), giver]
                    .into_iter()
                    .flatten()
                    .collect();
                dim(ui, &parts.join("   |   "));
            },
            |ui| match details.ends_at_unix_ms {
                Some(end) => {
                    let left = seconds_until(end);
                    let ink = match left {
                        0..=120 => RED,
                        121..=600 => AMBER,
                        _ => TEXT,
                    };
                    big(ui, &time_left(left), 26.0, ink);
                }
                None => dim(ui, "No time limit"),
            },
        );
    });
}

const MOST_SHOWN: usize = 6;

/// Up to three objectives in one column, or six in two.
fn objectives(ui: &mut Ui, steps: &[Step]) {
    let shown = &steps[..steps.len().min(MOST_SHOWN)];
    if shown.len() <= 3 {
        shown.iter().for_each(|step| objective(ui, step));
        return;
    }
    let (left, right) = shown.split_at(shown.len().div_ceil(2));
    ui.columns(2, |columns| {
        left.iter()
            .for_each(|step| objective(&mut columns[0], step));
        right
            .iter()
            .for_each(|step| objective(&mut columns[1], step));
    });
}

/// What [`objectives`] had no room for, such as `2 more, 3 done`.
fn not_shown(steps: &[Step]) -> Option<String> {
    let hidden = steps.get(MOST_SHOWN..).filter(|rest| !rest.is_empty())?;
    let count = |state| hidden.iter().filter(|step| step.state == state).count();
    let parts: Vec<_> = [
        (count(State::Open), "more"),
        (count(State::Failed), "failed"),
        (count(State::Done), "done"),
    ]
    .iter()
    .filter(|(count, _)| *count > 0)
    .map(|(count, word)| format!("{count} {word}"))
    .collect();
    Some(format!("not shown: {}", parts.join(", ")))
}

fn objective(ui: &mut Ui, step: &Step) {
    let ink = match step.state {
        State::Current => accent(),
        State::Open => TEXT,
        State::Failed => RED,
        State::Done | State::Withdrawn => DIM,
    };
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let (rect, _) = ui.allocate_exact_size(vec2(18.0, 24.0), Sense::hover());
        let middle = rect.center();
        let mark = |points: &[(f32, f32)], ink| {
            let points = points.iter().map(|(x, y)| middle + vec2(*x, *y)).collect();
            ui.painter().add(Shape::line(points, stroke(2.5, ink)));
        };
        match step.state {
            State::Done => mark(&[(-7.0, 0.0), (-2.0, 5.0), (7.0, -6.0)], accent()),
            State::Failed => {
                mark(&[(-5.0, -5.0), (5.0, 5.0)], RED);
                mark(&[(-5.0, 5.0), (5.0, -5.0)], RED);
            }
            _ => {
                ui.painter().circle_stroke(middle, 6.0, stroke(2.0, ink));
            }
        }
        let words = RichText::new(&step.text).size(20.0).color(ink);
        ui.add(egui::Label::new(words).wrap());
    });
}

/// One dot per objective, unless there are too many to take in.
fn pips(ui: &mut Ui, done: u32, total: u32) {
    if !(1..=10).contains(&total) {
        return;
    }
    let (rect, _) = ui.allocate_exact_size(vec2(total as f32 * 20.0, 20.0), Sense::hover());
    for i in 0..total {
        let center = pos2(rect.left() + 8.0 + i as f32 * 20.0, rect.center().y);
        let ink = if i < done { accent() } else { EDGE };
        ui.painter().circle_filled(center, 6.0, ink);
    }
}

fn unix_now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |since| since.as_secs_f64())
}

fn seconds_until(unix_ms: i64) -> i64 {
    (unix_ms as f64 / 1000.0 - unix_now()).max(0.0) as i64
}

fn time_left(seconds: i64) -> String {
    let (days, hours) = (seconds / 86_400, seconds / 3600 % 24);
    let (minutes, rest) = (seconds / 60 % 60, seconds % 60);
    if seconds <= 0 {
        "Time up".to_owned()
    } else if days > 0 {
        format!("{days}d {hours}h left")
    } else if hours > 0 {
        format!("{hours}:{minutes:02}:{rest:02} left")
    } else {
        format!("{minutes}:{rest:02} left")
    }
}

fn pilot(ui: &mut Ui, frame: &Frame, survival: &Survival, roomy: bool) {
    card(ui, "PILOT", |ui| {
        ui.columns(2, |columns| {
            meter(&mut columns[0], frame, "health", "Health");
            meter(&mut columns[1], frame, "oxygen", &survival.oxygen());
            meter(&mut columns[0], frame, "hunger", &survival.food());
            meter(&mut columns[1], frame, "thirst", &survival.water());
        });
        if !roomy {
            return;
        }
        ui.columns(4, |columns| {
            stat(&mut columns[0], "Heart rate", &text(frame, "heart_rate"));
            stat(&mut columns[1], "Outside", &text(frame, "ext_temp"));
            stat(&mut columns[2], "Gravity", &text(frame, "gravity"));
            stat(&mut columns[3], "Air", &text(frame, "breathable"));
        });
    });
}

fn card(ui: &mut Ui, title: &str, contents: impl FnOnce(&mut Ui)) {
    // New cards slide in from the right.
    let here = arrival(ui, title);
    let aside = ((1.0 - here) * 90.0) as i8;
    ui.scope(|ui| {
        ui.multiply_opacity(here);
        egui::Frame::new()
            .fill(CARD)
            .stroke(stroke(1.0, EDGE.lerp_to_gamma(accent(), 0.25)))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::symmetric(20, 14))
            .outer_margin(Margin {
                left: aside,
                right: -aside,
                ..Margin::ZERO
            })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 8.0;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if let Some(icon) = icon(title) {
                        ui.label(RichText::new(icon).size(20.0).color(accent()));
                    }
                    ui.label(RichText::new(title).size(16.0).color(accent()));
                });
                contents(ui);
            });
    });
}

/// A small heading over a reading.
fn caption(ui: &mut Ui, label: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if let Some(icon) = icon(label) {
            ui.label(RichText::new(icon).size(18.0).color(accent()));
        }
        ui.label(RichText::new(label).size(17.0).color(DIM));
    });
}

fn row(ui: &mut Ui, left: impl FnOnce(&mut Ui), right: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        left(ui);
        ui.with_layout(Layout::right_to_left(Align::Center), right);
    });
}

fn big(ui: &mut Ui, value: &str, size: f32, color: Color32) {
    ui.label(RichText::new(value).size(size).color(color));
}

fn dim(ui: &mut Ui, value: &str) {
    ui.label(RichText::new(value).size(20.0).color(DIM));
}

fn stat(ui: &mut Ui, label: &str, value: &str) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        caption(ui, label);
        ui.label(RichText::new(value).size(24.0));
    });
}

fn stroke(width: f32, color: Color32) -> egui::Stroke {
    egui::Stroke::new(width, color)
}

fn color(level: Level) -> Color32 {
    match level {
        Level::Good => accent(),
        Level::Warning => AMBER,
        Level::Danger => RED,
    }
}

fn meter(ui: &mut Ui, frame: &Frame, id: &str, label: &str) {
    let (ratio, level) = fill(frame, id).unwrap_or((0.0, Level::Good));
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        row(
            ui,
            |ui| {
                if let Some(icon) = icon(id) {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.label(RichText::new(icon).size(20.0).color(ink(id, level)));
                }
                dim(ui, label);
            },
            |ui| big(ui, &text(frame, id), 22.0, ink(id, level)),
        );
        let ratio = glide(ui, id, ratio);
        let glow = 0.6 + 0.4 * attention(ui, level);
        bar(ui, ratio, ink(id, level).gamma_multiply(glow), 10.0);
    });
}

fn bar(ui: &mut Ui, ratio: f32, color: Color32, height: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    ui.painter().rect_filled(rect, height / 2.0, TRACK);
    let mut filled = rect;
    filled.set_width(rect.width() * ratio.clamp(0.0, 1.0));
    ui.painter().rect_filled(filled, height / 2.0, color);
}

/// Points along a circle. Angles run clockwise from the right, as the screen's y axis points down.
fn arc(center: egui::Pos2, radius: f32, from: f32, to: f32, line: egui::Stroke) -> Shape {
    let points = (0..=48)
        .map(|i| {
            let angle = egui::lerp(from..=to, i as f32 / 48.0);
            center + radius * vec2(angle.cos(), angle.sin())
        })
        .collect();
    Shape::line(points, line)
}

const DIAL: f32 = 184.0;

fn dial_space(ui: &mut Ui, label: &str) -> (Rect, f32) {
    let width = ui.available_width();
    let side = width.min(DIAL);
    let (rect, _) = ui.allocate_exact_size(vec2(width, side + 30.0), Sense::hover());
    let circle = Rect::from_center_size(
        pos2(rect.center().x, rect.top() + side / 2.0),
        vec2(side, side),
    );
    let below = pos2(rect.center().x, rect.bottom());
    let font = FontId::proportional(20.0);
    ui.painter()
        .text(below, Align2::CENTER_BOTTOM, label, font, DIM);
    (circle, side / 2.0 - 12.0)
}

fn dial(ui: &mut Ui, frame: &Frame, id: &str, label: &str) {
    let (rect, radius) = dial_space(ui, label);
    let (from, to) = (0.75 * PI, 2.25 * PI);
    let center = rect.center();
    let painter = ui.painter();
    painter.add(arc(center, radius, from, to, stroke(12.0, TRACK)));
    let mut paint = DIM;
    if let Some((ratio, level)) = fill(frame, id) {
        paint = ink(id, level);
        let ratio = glide(ui, id, ratio);
        let calling = attention(ui, level);
        if ratio > 0.0 {
            let end = egui::lerp(from..=to, ratio);
            let strength = if level == Level::Good {
                0.18
            } else {
                0.08 + 0.3 * calling
            };
            let glow = stroke(22.0, paint.gamma_multiply(strength));
            painter.add(arc(center, radius, from, end, glow));
            painter.add(arc(center, radius, from, end, stroke(12.0, paint)));
        }
    }
    let font = FontId::proportional(radius * 0.42);
    painter.text(center, Align2::CENTER_CENTER, text(frame, id), font, paint);
    if let Some(icon) = icon(id) {
        let at = center + vec2(0.0, radius * 0.72);
        let font = FontId::proportional(26.0);
        painter.text(at, Align2::CENTER_CENTER, icon, font, paint);
    }
}

fn mode_badge(ui: &mut Ui, frame: &Frame) {
    let Some((mode, ready)) = flight_mode(frame) else {
        return;
    };
    let name = match mode {
        Mode::Navigation => "NAV",
        Mode::Scm => "SCM",
        Mode::Stealth => "STEALTH",
        Mode::Unspecified => return,
    };
    let (words, ink) = if ready {
        (name.to_owned(), TEXT)
    } else {
        (format!("{name} switching"), AMBER)
    };
    egui::Frame::new()
        .stroke(stroke(1.5, ink.gamma_multiply(0.6)))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(12, 3))
        .show(ui, |ui| big(ui, &words, 20.0, ink));
}

/// A generic ship seen from above, nose up, with one arc for each shield face it has.
fn shields(ui: &mut Ui, frame: &Frame) {
    // Navigation mode turns the shields off, so an empty ring there is not damage.
    let navigating = matches!(flight_mode(frame), Some((Mode::Navigation, _)));
    let label = if navigating && number(frame, "shields") == Some(0.0) {
        "Shields off (NAV)".to_owned()
    } else {
        format!("Shields {}", text(frame, "shields"))
    };
    let (rect, radius) = dial_space(ui, &label);
    let center = rect.center();
    let painter = ui.painter();
    let hull = [
        (0.0, -0.5),
        (0.4, 0.35),
        (0.0, 0.18),
        (-0.4, 0.35),
        (0.0, -0.5),
    ]
    .map(|(x, y)| center + radius * vec2(x, y));
    painter.add(Shape::line(hull.to_vec(), stroke(2.0, DIM)));

    let faces = [
        ("shield_front", 1.5),
        ("shield_right", 0.0),
        ("shield_back", 0.5),
        ("shield_left", 1.0),
    ];
    let found: Vec<_> = faces
        .iter()
        .filter_map(|(id, turn)| Some((glide(ui, id, number(frame, id)? as f32), turn * PI)))
        .collect();
    let draw = |strength: f32, from: f32, to: f32| {
        let ink = match strength {
            _ if navigating => DIM,
            s if s <= 0.2 => RED,
            s if s <= 0.5 => AMBER,
            _ => accent(),
        };
        painter.add(arc(center, radius, from, to, stroke(10.0, TRACK)));
        if navigating && strength <= 0.0 {
            return;
        }
        let ink = ink.gamma_multiply(if strength > 0.0 { 1.0 } else { 0.35 });
        painter.add(arc(center, radius, from, to, stroke(10.0, ink)));
    };
    if found.len() > 1 {
        for (strength, middle) in found {
            draw(strength, middle - 0.21 * PI, middle + 0.21 * PI);
        }
    } else if let Some(strength) = number(frame, "shields") {
        // A bubble shield has a single face.
        draw(strength as f32, 0.0, 2.0 * PI);
    }
}

fn grouped(value: i64) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{grouped, time_left};

    #[test]
    fn time_left_uses_the_largest_useful_units() {
        assert_eq!(time_left(0), "Time up");
        assert_eq!(time_left(65), "1:05 left");
        assert_eq!(time_left(3_725), "1:02:05 left");
        assert_eq!(time_left(93_600), "1d 2h left");
    }

    #[test]
    fn numbers_are_grouped_in_thousands() {
        assert_eq!(grouped(7), "7");
        assert_eq!(grouped(999), "999");
        assert_eq!(grouped(12_400), "12,400");
        assert_eq!(grouped(1_257_793), "1,257,793");
    }
}
