//! Reads the game's log, for what the telemetry leaves out.
//!
//! Off unless `~/.config/sc-ui/game-log-path` holds the path of `Game.log`. Only ever reads it.

use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    os::unix::fs::MetadataExt,
    path::PathBuf,
    time::{Duration, Instant},
};

use crate::{hangar::Queue, loadout::Loadout, missions::Missions};

const READ_EVERY: Duration = Duration::from_millis(500);
/// The most to read at once, so that catching up with a long log doesn't freeze the panel.
const READ_MOST: u64 = 2 * 1024 * 1024;
/// A notice can run over several lines, but not over this many.
const NOTICE_LINES: usize = 6;

/// A message the game showed on screen.
#[derive(Debug, PartialEq)]
pub struct Notice {
    /// Seconds since the Unix epoch.
    pub at: f64,
    pub text: String,
    pub mission: String,
    pub objective: String,
}

/// Everything learned from the current log.
#[derive(Default)]
pub struct Findings {
    pub queue: Queue,
    pub missions: Missions,
    pub loadout: Loadout,
    partial: Option<(f64, String, usize)>,
}

impl Findings {
    pub fn line(&mut self, line: &str) {
        if let Some((_, start)) = line.split_once("Added notification \"") {
            self.partial = timestamp(line).map(|at| (at, start.to_owned(), 0));
        } else if let Some((_, text, lines)) = &mut self.partial {
            // Each further line starts with its own time.
            let more = line.split_once("Z> ").map_or(line, |(_, more)| more);
            text.push(' ');
            text.push_str(more);
            *lines += 1;
        } else {
            if line.contains("<EndMission>") {
                if let Some(mission) = between(line, "MissionId[", "]") {
                    self.missions.ended(mission);
                }
            }
            self.loadout.line(line);
            return;
        }

        let Some((at, text, lines)) = &self.partial else {
            return;
        };
        if let Some((shown, about)) = text.split_once("\" [") {
            let notice = Notice {
                at: *at,
                text: shown.split_whitespace().collect::<Vec<_>>().join(" "),
                mission: between(about, "MissionId: [", "]").unwrap_or("").to_owned(),
                objective: between(about, "ObjectiveId: [", "]")
                    .unwrap_or("")
                    .to_owned(),
            };
            self.queue.notice(&notice);
            self.missions.notice(&notice);
            self.partial = None;
        } else if *lines > NOTICE_LINES {
            self.partial = None;
        }
    }
}

pub struct GameLog {
    path: Option<PathBuf>,
    pub findings: Findings,
    file_id: u64,
    offset: u64,
    /// Bytes after the last complete line.
    rest: Vec<u8>,
    last_read: Option<Instant>,
}

impl Default for GameLog {
    fn default() -> Self {
        Self {
            path: configured_log(),
            findings: Findings::default(),
            file_id: 0,
            offset: 0,
            rest: Vec::new(),
            last_read: None,
        }
    }
}

impl GameLog {
    pub fn follow(&mut self) {
        if self
            .last_read
            .is_none_or(|last| last.elapsed() > READ_EVERY)
        {
            self.last_read = Some(Instant::now());
            // A log that can't be read now, such as during a game restart, is tried again.
            let _ = self.read_new_lines();
        }
    }

    fn read_new_lines(&mut self) -> std::io::Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        let mut file = File::open(path)?;
        let about = file.metadata()?;
        // The game starts a new log each time it runs.
        if about.ino() != self.file_id || about.len() < self.offset {
            self.findings = Findings::default();
            self.rest.clear();
            self.file_id = about.ino();
            self.offset = 0;
        }
        if about.len() == self.offset {
            return Ok(());
        }
        file.seek(SeekFrom::Start(self.offset))?;
        self.offset += file.take(READ_MOST).read_to_end(&mut self.rest)? as u64;
        if let Some(end) = self.rest.iter().rposition(|byte| *byte == b'\n') {
            let complete: Vec<u8> = self.rest.drain(..=end).collect();
            for line in String::from_utf8_lossy(&complete).lines() {
                self.findings.line(line);
            }
        }
        Ok(())
    }
}

fn configured_log() -> Option<PathBuf> {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".config")))?;
    let path = std::fs::read_to_string(config.join("sc-ui/game-log-path")).ok()?;
    let path = path.trim();
    (!path.is_empty()).then(|| PathBuf::from(path))
}

pub fn between<'a>(text: &'a str, start: &str, end: &str) -> Option<&'a str> {
    Some(text.split_once(start)?.1.split_once(end)?.0)
}

/// Reads the UTC time that starts a log line, such as `<2026-12-23T12:03:35.458Z>`.
fn timestamp(line: &str) -> Option<f64> {
    let (stamp, _) = line.strip_prefix('<')?.split_once("Z>")?;
    let (date, time) = stamp.split_once('T')?;
    let mut date = date.split('-').map(|part| part.parse::<i64>().ok());
    let (year, month, day) = (date.next()??, date.next()??, date.next()??);
    let mut time = time.split(':').map(|part| part.parse::<f64>().ok());
    let (hours, minutes, seconds) = (time.next()??, time.next()??, time.next()??);
    // Days since the epoch, counting years from March so that leap days come last.
    let year = if month <= 2 { year - 1 } else { year };
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let days = 365 * year + year / 4 - year / 100 + year / 400 + day_of_year - 719_468;
    Some(days as f64 * 86_400.0 + hours * 3600.0 + minutes * 60.0 + seconds)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_times_are_read_as_utc() {
        assert_eq!(timestamp("<1970-01-01T00:00:01.500Z> x"), Some(1.5));
        assert_eq!(
            timestamp("<2024-02-29T00:00:00.000Z>"),
            Some(1_709_164_800.0)
        );
        assert_eq!(timestamp("no time here"), None);
    }
}
