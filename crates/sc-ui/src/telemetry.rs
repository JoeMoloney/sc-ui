//! Connecting to the game.

use sc_telemetry_client::{
    stream::{self, GameTask, Receivers},
    Passphrase, PassphraseError,
};

pub fn passphrase_from_env() -> Option<String> {
    std::env::var("SC_TELEMETRY_PASSPHRASE").ok()
}

/// Starts the background connection. Must run inside a Tokio runtime.
pub fn connect(
    secret: &str,
    after_rejection: bool,
) -> Result<(GameTask, Receivers), PassphraseError> {
    let addr = std::env::var("SC_TELEMETRY_ADDR").unwrap_or_else(|_| "127.0.0.1:2942".to_owned());
    let passphrase = Passphrase::parse(secret)?;
    let (senders, receivers) = stream::channels();
    let task = stream::spawn(
        stream::Dial {
            addr,
            passphrase,
            after_rejection,
            fast_until: None,
        },
        senders,
    );
    Ok((task, receivers))
}
