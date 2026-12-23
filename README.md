# sc-ui

Unofficial Star Citizen tools. This project is independent, and is neither endorsed
nor supported by Roberts Space Industries or Cloud Imperium Games.

| Tool | What it does |
|---|---|
| `sc-ui` | Side panel and terminal view of your ship, flight, quantum travel, vitals, loadout and contract |

## Run SC UI

Needs Rust 1.88+ and `protoc`. In the game, turn on **Game Telemetry** under
**Options > Comms, FOIP, VR & Head Tracking**, then:

    cargo run --release -p sc-ui -- ui      # side panel window, 1280x1440
    cargo run --release -p sc-ui -- live    # terminal

Paste the passphrase when asked. It isn't stored. Telemetry stays on this computer.

The panel has no title bar: drag it by its header, and close it with the X.

To try it without the game, start the fake game and follow what it prints:

    cargo run -p sc-ui --example fake_game

### Change the panel while it's open

Start the window once, from the repo folder:

    cargo run --workspace --features sc-ui/live-edit --bin sc-ui -- ui

Then edit `crates/sc-ui-panel` and build. The open window picks up the new version:

    cargo build --workspace --features sc-ui/live-edit

Use exactly these commands, so both halves are built alike. Restart the window after
changing `crates/sc-ui`, dependencies, or the `Panel` trait and `Game` struct. A reload
resets the session's balance change.

### Hangar queue timer, loadout and full objective list

The telemetry doesn't cover hangar queues or what you carry, and names only one objective of a
contract. The game's log has all three. To use it, put the path of your `Game.log` in
`~/.config/sc-ui/game-log-path`. SC UI only reads the log. It isn't one of CIG's
telemetry interfaces, so this is off by default.

## SDK

Uses CIG's [Star Citizen SDK](https://github.com/cig-oss/starcitizen-sdk) under its
Developer Terms: free, non-commercial tools only, and telemetry must never trigger a
gameplay action. Update the SDK tag in `Cargo.toml` when the game updates.
