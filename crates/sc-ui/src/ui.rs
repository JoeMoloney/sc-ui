//! The side panel window. It owns the connection; `sc-ui-panel` does the drawing.

use std::{error::Error, time::Duration};

use eframe::egui::{self, ViewportBuilder};
use sc_telemetry_client::{
    stream::{GameTask, Receivers},
    ConnectionStatus, PASSPHRASE_HINT,
};
use sc_ui_panel::{Game, Panel};

use crate::telemetry;

const SIZE: [f32; 2] = [1280.0, 1440.0];
/// Five redraws a second, to leave the GPU to the game.
const REDRAW: Duration = Duration::from_millis(200);

pub fn run() -> Result<(), Box<dyn Error>> {
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title("SC UI")
            .with_app_id("sc-ui")
            .with_inner_size(SIZE)
            .with_min_inner_size([480.0, 600.0])
            .with_decorations(false),
        ..Default::default()
    };
    eframe::run_native(
        "sc-ui",
        options,
        Box::new(|cc| {
            cc.egui_ctx.set_theme(egui::Theme::Dark);
            Ok(Box::new(Window::new()))
        }),
    )
    .map_err(|error| error.to_string().into())
}

struct Window {
    panel: Box<dyn Panel>,
    game: Option<(GameTask, Receivers)>,
    problem: Option<String>,
    rejected: bool,
    #[cfg(feature = "live-edit")]
    reloader: crate::live_edit::Reloader,
}

impl Window {
    fn new() -> Self {
        let mut window = Self {
            panel: sc_ui_panel::create(),
            game: None,
            problem: None,
            rejected: false,
            #[cfg(feature = "live-edit")]
            reloader: crate::live_edit::Reloader::new(),
        };
        if let Some(secret) = telemetry::passphrase_from_env() {
            window.connect(&secret);
        }
        window
    }

    fn connect(&mut self, secret: &str) {
        if secret.trim().is_empty() {
            self.problem = Some("Enter the passphrase from the game first.".to_owned());
            return;
        }
        match telemetry::connect(secret, self.rejected) {
            Ok(game) => {
                self.game = Some(game);
                self.problem = None;
            }
            Err(error) => self.problem = Some(error.to_string()),
        }
    }
}

impl eframe::App for Window {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        ctx.request_repaint_after(REDRAW);
        #[cfg(feature = "live-edit")]
        {
            if let Some(panel) = self.reloader.poll() {
                self.panel = panel;
            }
            crate::live_edit::screenshot(ctx);
        }

        let mut status = self.game.as_ref().map(|(_, rx)| rx.status.borrow().clone());
        if status == Some(ConnectionStatus::Unauthenticated) {
            if let Some((task, _)) = self.game.take() {
                task.abort();
            }
            self.rejected = true;
            self.problem = Some(PASSPHRASE_HINT.to_owned());
            status = None;
        }
        // Do not show old readings as if they were live.
        let frame = match (&self.game, &status) {
            (Some((_, rx)), Some(ConnectionStatus::Connected)) => rx.frames.borrow().clone(),
            _ => None,
        };

        let contract = self
            .game
            .as_ref()
            .map(|(_, rx)| rx.contract.borrow().clone());
        let submitted = self.panel.draw(
            ctx,
            &Game {
                frame: frame.as_ref(),
                status: status.as_ref(),
                problem: self.problem.as_deref(),
                contract: contract.as_ref().and_then(|kept| kept.current()),
            },
        );
        if let Some(secret) = submitted {
            self.connect(&secret);
        }
    }
}
