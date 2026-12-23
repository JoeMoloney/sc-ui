# SC UI

An unofficial side panel for Star Citizen, built on CIG's 5.0 Telemetry API. It fills the free
1280x1440 strip beside the game. See `README.md` for how to run it.

## Rules

- Telemetry must never trigger a gameplay action. Only the player's own input may.
- Free, non-commercial and Star Citizen only. Always marked unofficial. No CIG artwork or logos.
- Telemetry stays on the player's computer. The passphrase never goes in the repo, a settings file
  or a log: pass it in `SC_TELEMETRY_PASSPHRASE`.
- `Game.log` is only ever read, and only if `~/.config/sc-ui/game-log-path` names it.
- The owner makes the commits.

## Layout

- `crates/sc-ui`: the window, the connection and the terminal view.
- `crates/sc-ui-panel`: everything drawn, and what it works out from the data.
- `crates/sc-ui/examples/fake_game.rs`: a made-up game. Arguments, which combine: `on-foot`,
  `landing`, `takeoff`, `no-contract`. `FAKE_SHIP=ARGO_MOLE` sets the ship.

## Checks

    cargo fmt
    cargo clippy --workspace --all-targets --features sc-ui/live-edit -- -D warnings
    cargo test --workspace --features sc-ui/live-edit

Set `CARGO_TARGET_DIR` to another folder for these while the panel is open. A build in `target`
goes straight to the open window.

## Live editing

`cargo build --workspace --features sc-ui/live-edit` sends new panel code to the open window.

- A reload resets timers, graphs and the balance change. Don't send one during a quantum jump.
- After changing the `Panel` trait or `Game` struct, raise the number in
  `sc_ui_panel_create_v2`, in `sc-ui-panel/src/lib.rs` and `sc-ui/src/live_edit.rs`, and restart.
- For movement use `style::keep_moving`, never `request_repaint()`, which took a whole core.

## What we learned about the game's data

- Hydrogen reads 0% with the engines off, and in crew and turret seats. It means "no data".
- A contract names only its current objective. The log has the others as they appear.
- Hangar queues and the loadout are only in the log. Dropping worn gear from the inventory screen
  names no item there, so the panel can't see it.
- Mining has no useful data: no rock, scan or laser readings.
- Not sent at all: gun ammo, missile counts, the target, damage to single parts.
- The server reports about once a second. 15 fps is a good server, 10 is slow and 5 is bad.
- Shields are off in NAV mode and refill in SCM.
- Quantum travel works from about 11 km above a planet. That is a rule of thumb from playing.
