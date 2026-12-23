//! SC UI: live fuel and travel status from your own Star Citizen client. Read-only.

#[cfg(feature = "live-edit")]
mod live_edit;
mod telemetry;
mod ui;

use std::{
    error::Error,
    io::{stdout, IsTerminal},
    process::ExitCode,
    time::Duration,
};

use sc_telemetry_client::{ConnectionStatus, PASSPHRASE_HINT};
use sc_ui_panel::fields::text;

const USAGE: &str = "Usage: sc-ui ui
       sc-ui live [--once]

  ui       Open the side panel window (1280x1440)
  live     Show fuel and travel status in the terminal, refreshed every second
  --once   Print the first reading and exit (gives up after 10 seconds)

The passphrase comes from SC_TELEMETRY_PASSPHRASE. Without it, SC UI asks.
SC_TELEMETRY_ADDR overrides the address (default 127.0.0.1:2942).";

/// Field ids from the SDK catalogue, with the labels shown here.
const ROWS: &[(&str, &str)] = &[
    ("veh_name", "Ship"),
    ("location", "Location"),
    ("speed", "Speed"),
    ("h2_fuel", "Hydrogen fuel"),
    ("qt_fuel", "Quantum fuel"),
    ("qt_state", "Quantum drive"),
    ("qt_dest", "Destination"),
    ("qt_dist", "Distance"),
    ("qt_eta", "ETA"),
];

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        ["ui"] => ui::run(),
        ["live"] => live(false).await,
        ["live", "--once"] => live(true).await,
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("sc-ui: {error}");
            ExitCode::FAILURE
        }
    }
}

async fn live(once: bool) -> Result<(), Box<dyn Error>> {
    let secret = match telemetry::passphrase_from_env() {
        Some(value) => value,
        None => rpassword::prompt_password("Game Telemetry Passphrase: ")?,
    };
    let (task, receivers) = telemetry::connect(&secret, false)?;

    let redraw = !once && stdout().is_terminal();
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    let mut ticks = 0;
    let result = loop {
        tokio::select! {
            _ = tick.tick() => {}
            _ = tokio::signal::ctrl_c() => break Ok(()),
        }
        ticks += 1;

        let status = receivers.status.borrow().clone();
        if matches!(status, ConnectionStatus::Unauthenticated) {
            break Err(PASSPHRASE_HINT.into());
        }
        let connected = matches!(status, ConnectionStatus::Connected);
        let frame = receivers.frames.borrow().clone();

        if once && !(connected && frame.is_some()) {
            if ticks > 10 {
                break Err(format!("no telemetry after 10 seconds ({status:?})").into());
            }
            continue;
        }

        if redraw {
            print!("\x1b[2J\x1b[H");
        }
        println!("SC UI  {status:?}");
        // Do not show old readings as if they were live.
        if let Some(frame) = frame.as_ref().filter(|_| connected) {
            for (id, label) in ROWS {
                println!("  {label:<14} {}", text(frame, id));
            }
        }
        if once {
            break Ok(());
        }
    };
    task.abort();
    result
}
