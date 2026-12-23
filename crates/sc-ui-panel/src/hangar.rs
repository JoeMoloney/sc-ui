//! Follows the hangar queue through the game's log, as the telemetry says nothing about it.

use crate::log::Notice;

const SHOW_READY_FOR: f64 = 60.0;
/// A request that never completes, for example after leaving, is dropped.
const GIVE_UP_AFTER: f64 = 30.0 * 60.0;

/// Times are in seconds since the Unix epoch.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Queue {
    #[default]
    None,
    Waiting {
        since: f64,
        place: Option<u32>,
        estimate: Option<f64>,
    },
    Ready {
        at: f64,
        waited: f64,
    },
}

#[derive(Debug, PartialEq)]
pub enum Status {
    Waiting {
        waited: f64,
        place: Option<u32>,
        estimate: Option<f64>,
    },
    Ready {
        waited: f64,
    },
}

impl Queue {
    pub fn notice(&mut self, notice: &Notice) {
        if notice.text.starts_with("Joined hangar queue") {
            *self = Self::Waiting {
                since: notice.at,
                place: number_after(&notice.text, "Your place: ").map(|n| n as u32),
                estimate: number_after(&notice.text, "estimated wait: "),
            };
        } else if notice.text.starts_with("Hangar Request Completed") {
            // Most requests complete without a queue, and need no card.
            if let Self::Waiting { since, .. } = *self {
                *self = Self::Ready {
                    at: notice.at,
                    waited: notice.at - since,
                };
            }
        }
    }

    pub fn status(&self, now: f64) -> Option<Status> {
        match *self {
            Self::Waiting {
                since,
                place,
                estimate,
            } if now - since < GIVE_UP_AFTER => Some(Status::Waiting {
                waited: (now - since).max(0.0),
                place,
                estimate,
            }),
            Self::Ready { at, waited } if now - at < SHOW_READY_FOR => {
                Some(Status::Ready { waited })
            }
            _ => None,
        }
    }
}

fn number_after(line: &str, label: &str) -> Option<f64> {
    let (_, rest) = line.split_once(label)?;
    let end = rest
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(rest.len());
    rest[..end].trim_end_matches('.').parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::log::Findings;

    const JOIN: [&str; 2] = [
        "<2026-12-23T12:03:35.458Z> [Notice] <SHUDEvent_OnNotification> Added notification \"Joined hangar queue.",
        "<2026-12-23T12:03:35.458Z> Your place: 1. Max. estimated wait: 100.000000 s.: \" [30] to queue. New queue size: 1",
    ];
    const DONE: &str = "<2026-12-23T12:04:35.458Z> [Notice] <SHUDEvent_OnNotification> Added notification \"Hangar Request Completed: \" [31] to queue.";
    const JOINED_AT: f64 = 1_798_027_415.458;

    fn read(lines: &[&str]) -> Queue {
        let mut findings = Findings::default();
        lines.iter().for_each(|line| findings.line(line));
        findings.queue
    }

    #[test]
    fn a_queue_shows_its_place_estimate_and_wait() {
        let status = read(&JOIN).status(JOINED_AT + 30.0);
        let expected = Status::Waiting {
            waited: 30.0,
            place: Some(1),
            estimate: Some(100.0),
        };
        assert_eq!(status, Some(expected));
        assert_eq!(read(&JOIN).status(JOINED_AT + 3600.0), None);
    }

    #[test]
    fn completion_stops_the_wait_then_clears() {
        let reader = read(&[JOIN[0], JOIN[1], DONE]);
        let ready = Some(Status::Ready { waited: 60.0 });
        assert_eq!(reader.status(JOINED_AT + 70.0), ready);
        assert_eq!(reader.status(JOINED_AT + 200.0), None);
    }

    #[test]
    fn a_request_without_a_queue_shows_nothing() {
        assert_eq!(read(&[DONE]).status(JOINED_AT + 61.0), None);
    }
}
