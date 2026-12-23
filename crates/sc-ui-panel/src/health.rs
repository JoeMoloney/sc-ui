//! Works out whether trouble comes from the server, the connection or this computer.
//!
//! The scales come from playing: neither the game nor its SDK says what is normal.

use std::collections::VecDeque;

use sc_telemetry_proto::v1::{GameDebugInfo, TelemetryStreamResponse as Frame};

/// The server reports about once a second.
const KEPT: usize = 120;
/// Single reports jump around too much to judge by.
const AVERAGED: usize = 5;
/// Reports for which a server hitch still counts.
const HITCHES_IN: usize = 10;
/// Without a new report for this many seconds, the server has probably stopped.
const SILENT_AFTER: f64 = 5.0;

/// Readings that count as bad, middling and good.
const SERVER: [f32; 3] = [5.0, 10.0, 15.0];
const COMPUTER: [f32; 3] = [20.0, 30.0, 50.0];
const PING: [f32; 3] = [250.0, 150.0, 80.0];
const LOSS: [f32; 3] = [5.0, 2.0, 0.0];

/// From 0 for bad, through 0.5 for middling, to 1 for good.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub struct Quality(pub f32);

impl Quality {
    fn on(scale: [f32; 3], value: f32) -> Self {
        let [bad, middling, good] = scale;
        let upper = (value - middling) / (good - middling);
        let lower = (value - bad) / (middling - bad);
        Self(if upper > 0.0 {
            0.5 + upper.min(1.0) / 2.0
        } else {
            lower.clamp(0.0, 1.0) / 2.0
        })
    }

    fn at_most(self, limit: f32) -> Self {
        Self(self.0.min(limit))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Report {
    pub server_fps: f32,
    /// The slowest server frame, in milliseconds.
    slowest: f32,
    hitches: u32,
    ping: f32,
    loss: f32,
    fps: f32,
}

#[derive(Default)]
pub struct Health {
    pub reports: VecDeque<Report>,
    shard: Option<String>,
    /// When the last new server report came.
    reported_at: f64,
    now: f64,
}

/// `None` where there is nothing to judge by.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Verdict {
    pub server: Option<Quality>,
    pub connection: Option<Quality>,
    pub computer: Option<Quality>,
}

impl Health {
    pub fn follow(&mut self, now: f64, frame: &Frame) {
        self.now = now;
        let debug = frame.game.as_ref().and_then(|game| game.debug.as_ref());
        let Some((debug, report)) = debug.and_then(|debug| Some((debug, read(debug)?))) else {
            self.reports.clear();
            return;
        };
        if self.shard != debug.shard_id {
            self.shard.clone_from(&debug.shard_id);
            self.reports.clear();
        }
        let is_new = self.reports.back().is_none_or(|last| {
            (last.server_fps, last.slowest) != (report.server_fps, report.slowest)
        });
        if is_new {
            self.reported_at = now;
            self.reports.push_back(report);
            if self.reports.len() > KEPT {
                self.reports.pop_front();
            }
        } else if let Some(last) = self.reports.back_mut() {
            // The other readings don't wait for the server.
            (last.ping, last.loss, last.fps) = (report.ping, report.loss, report.fps);
        }
    }

    fn is_silent(&self) -> bool {
        !self.reports.is_empty() && self.now - self.reported_at > SILENT_AFTER
    }

    pub fn verdict(&self) -> Verdict {
        if self.reports.is_empty() {
            return Verdict {
                server: None,
                connection: None,
                computer: None,
            };
        }
        let mean = |of: fn(&Report) -> f32| {
            let recent = self.reports.iter().rev().take(AVERAGED);
            let count = recent.len() as f32;
            recent.map(of).sum::<f32>() / count
        };
        let recent = self.reports.iter().rev().take(HITCHES_IN);
        let hitches: u32 = recent.map(|report| report.hitches).sum();
        let server = mean(|report| report.server_fps);
        let (ping, loss) = (mean(|report| report.ping), mean(|report| report.loss));
        let fps = mean(|report| report.fps);
        let server = Quality::on(SERVER, server).at_most(match hitches {
            _ if self.is_silent() => 0.0,
            0 => 1.0,
            1 | 2 => 0.5,
            _ => 0.0,
        });
        Verdict {
            server: Some(server),
            connection: Some(Quality::on(PING, ping).at_most(Quality::on(LOSS, loss).0)),
            computer: Some(Quality::on(COMPUTER, fps)),
        }
    }
}

/// How one server report looks by itself, for the graph.
pub fn look(report: &Report) -> Quality {
    let hitched = if report.hitches > 0 { 0.5 } else { 1.0 };
    Quality::on(SERVER, report.server_fps).at_most(hitched)
}

fn read(debug: &GameDebugInfo) -> Option<Report> {
    let server = debug.server.as_ref()?;
    let network = debug.network.as_ref()?;
    Some(Report {
        server_fps: server.fps,
        slowest: server.max_frame_time_ms,
        hitches: server.hitch_count,
        ping: network.ping_ms,
        loss: network.packet_loss_percent,
        fps: debug.fps,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sc_telemetry_proto::v1::{GameFrame, NetworkStats, ServerPerformance};

    /// Feeds one report a second, each slightly different as in the game.
    fn after(seconds: u32, change: fn(&mut GameDebugInfo)) -> Health {
        let mut health = Health::default();
        for second in 0..seconds {
            let jitter = (second % 2) as f32 * 0.1;
            let mut debug = GameDebugInfo {
                fps: 56.0,
                main_thread_ms: 17.0,
                gpu_ms: Some(17.4),
                network: Some(NetworkStats {
                    ping_ms: 45.0,
                    ..Default::default()
                }),
                server: Some(ServerPerformance {
                    fps: 14.0 + jitter,
                    max_frame_time_ms: 75.0,
                    ..Default::default()
                }),
                ..Default::default()
            };
            change(&mut debug);
            health.follow(second.into(), &frame(debug));
        }
        health
    }

    fn frame(debug: GameDebugInfo) -> Frame {
        Frame {
            game: Some(GameFrame {
                debug: Some(debug),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[test]
    fn quality_follows_the_scale() {
        let server = |fps| Quality::on(SERVER, fps);
        assert_eq!(server(3.0), Quality(0.0));
        assert_eq!(server(10.0), Quality(0.5));
        assert_eq!(server(12.5), Quality(0.75));
        assert_eq!(server(15.0), Quality(1.0));
        assert_eq!(server(30.0), Quality(1.0));
        assert_eq!(Quality::on(PING, 40.0), Quality(1.0));
        assert_eq!(Quality::on(PING, 200.0), Quality(0.25));
        assert_eq!(Quality::on(PING, 900.0), Quality(0.0));
        assert_eq!(Quality::on(LOSS, 0.0), Quality(1.0));
    }

    /// Server, connection and computer.
    fn verdict(health: &Health) -> [f32; 3] {
        let verdict = health.verdict();
        [verdict.server, verdict.connection, verdict.computer]
            .map(|quality| quality.map_or(-1.0, |quality| quality.0))
    }

    #[test]
    fn each_kind_of_trouble_shows_only_at_its_source() {
        let well = verdict(&after(9, |_| {}));
        assert!(well.iter().all(|quality| *quality > 0.85));

        let server = |debug: &mut GameDebugInfo| {
            if let Some(server) = &mut debug.server {
                server.fps *= 0.3;
            }
        };
        let hitch = |debug: &mut GameDebugInfo| {
            if let Some(server) = &mut debug.server {
                server.hitch_count = 1;
            }
        };
        let loss = |debug: &mut GameDebugInfo| {
            if let Some(network) = &mut debug.network {
                network.packet_loss_percent = 5.0;
            }
        };
        let is = |health: &Health, server: f32, connection: f32, computer: f32| {
            assert_eq!(verdict(health), [server, connection, computer]);
        };
        is(&after(9, server), 0.0, 1.0, 1.0);
        is(&after(1, hitch), 0.5, 1.0, 1.0);
        is(&after(9, hitch), 0.0, 1.0, 1.0);
        is(&after(9, |debug| debug.fps = 18.0), well[0], 1.0, 0.0);
        is(&after(9, loss), well[0], 0.0, 1.0);
    }

    #[test]
    fn a_server_that_stops_reporting_is_bad() {
        let mut health = after(10, |_| {});
        let last = GameDebugInfo {
            network: Some(NetworkStats::default()),
            server: Some(ServerPerformance {
                fps: 14.1,
                max_frame_time_ms: 75.0,
                ..Default::default()
            }),
            ..Default::default()
        };
        health.follow(13.0, &frame(last.clone()));
        assert!(verdict(&health)[0] > 0.85);
        health.follow(17.0, &frame(last));
        assert_eq!(verdict(&health)[0], 0.0);
    }

    #[test]
    fn without_a_server_there_is_nothing_to_judge() {
        let mut health = after(9, |_| {});
        health.follow(10.0, &frame(GameDebugInfo::default()));
        assert_eq!(verdict(&health), [-1.0; 3]);
    }
}
