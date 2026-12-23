//! A stand-in for the game: loops a short made-up quantum jump, so SC UI can run without it.
//! Add `-- on-foot` to leave the ship out, `-- landing` to descend to a planet,
//! or `-- takeoff` to climb from one. `no-contract` can be added to any of them.
//! `FAKE_SHIP=ARGO_MOLE` sets the ship, for its colours.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sc_telemetry_mock::MockServer;
use sc_telemetry_proto::v1::*;

fn gauge(current: f32, max: f32) -> Option<Gauge> {
    Some(Gauge { current, max })
}

fn place(name: &str) -> LocationName {
    LocationName {
        id: name.to_owned(),
        display_name: name.to_owned(),
    }
}

const OBJECTIVES: [&str; 4] = [
    "Collect the boxes from the test depot",
    "Travel to Levski",
    "Deliver 3/5 boxes to the freight elevator on the far side of the station, then wait there for the dock worker to confirm every one of them",
    "Report back",
];

fn frame(step: u32, steps: u32, ends_at: i64) -> TelemetryStreamResponse {
    let t = step as f32 / steps as f32;
    let stage = (step * 4 / steps) as usize;
    // Align for the first fifth, then travel.
    let travel = ((t - 0.2) / 0.8).max(0.0);
    let moving = travel > 0.0;
    let quantum = VehicleQuantumTravel {
        state: if moving {
            QuantumTravelState::Traveling
        } else {
            QuantumTravelState::Aligning
        } as i32,
        spool_ratio: (t * 5.0).min(1.0),
        calibration_ratio: (t * 5.0).min(1.0),
        destination: Some(place("Levski")),
        eta_seconds: moving.then_some((1.0 - travel) * 130.0),
        remaining_distance_m: moving.then_some(f64::from(1.0 - travel) * 2.4e10),
    };
    let instruments = VehicleFlightInstruments {
        speed: 212.0,
        hydrogen_fuel: 0.82,
        quantum_fuel: Some(0.6 - 0.45 * travel),
        ..Default::default()
    };
    TelemetryStreamResponse {
        header: Some(FrameHeader {
            sequence: step.into(),
            ..Default::default()
        }),
        vehicle: Some(VehicleFrame {
            state: Some(VehicleState {
                name: "Test Ship".to_owned(),
                class_name: std::env::var("FAKE_SHIP").unwrap_or_default(),
                flight: Some(VehicleFlight {
                    instruments: Some(instruments),
                    ..Default::default()
                }),
                shields: Some(VehicleShields {
                    level: if moving { 0.0 } else { 0.66 },
                    faces: if moving {
                        vec![0.0; 4]
                    } else {
                        vec![1.0, 0.15, 0.45, 0.9]
                    },
                }),
                master_mode: Some(VehicleMasterModeState {
                    mode: if moving {
                        VehicleMasterMode::Navigation
                    } else {
                        VehicleMasterMode::Scm
                    } as i32,
                    spooled: t > 0.1,
                }),
                health: Some(0.93),
                quantum_travel: Some(quantum),
                ..Default::default()
            }),
        }),
        actor: Some(ActorFrame {
            vitals: Some(ActorVitals {
                health: gauge(98.0, 100.0),
                oxygen: gauge(0.45, 1.0),
                hunger: gauge(80.0, 100.0),
                thirst: gauge(60.0, 100.0),
                heart_rate: 72.0,
                gravity: 1.0,
                ..Default::default()
            }),
            state: Some(ActorState {
                tracked_contract: Some(ActorContract {
                    revision: stage as u32 + 1,
                    details: Some(ContractDetails {
                        contract_id: "test".to_owned(),
                        title: "Test Haul to Levski".to_owned(),
                        giver_name: "Test Haulage".to_owned(),
                        current_objective: Some(ContractObjective {
                            text: OBJECTIVES[stage].to_owned(),
                        }),
                        objectives_completed: stage as u32,
                        objectives_total: OBJECTIVES.len() as u32,
                        ends_at_unix_ms: Some(ends_at),
                    }),
                }),
                uec_balance: 100_000 + if t > 0.5 { 12_400 } else { 0 },
                location: Some(ActorLocation {
                    hierarchy: vec![place("Nyx System"), place("Deep Space")],
                    jurisdiction: Some(place("People's Alliance")),
                    armistice_zone: false,
                }),
                ..Default::default()
            }),
            environment: Some(ActorEnvironment {
                external_temperature: 21.0,
                ambient_radiation_rate: 0.0,
                breathable_atmosphere: true,
            }),
        }),
        game: Some(GameFrame {
            debug: Some(GameDebugInfo {
                fps: 61.0,
                network: Some(NetworkStats {
                    ping_ms: 42.0,
                    ..Default::default()
                }),
                // A bad patch from a third of the way in, with a new report every second.
                server: Some(ServerPerformance {
                    fps: if (0.33..0.6).contains(&t) { 4.0 } else { 12.5 }
                        + (step / 20 % 5) as f32 * 0.7,
                    max_frame_time_ms: 70.0,
                    hitch_count: u32::from((0.4..0.5).contains(&t)),
                    ..Default::default()
                }),
                ..Default::default()
            }),
            ..Default::default()
        }),
        ..Default::default()
    }
}

/// Descends from 2 km: fast at first, then slowing for a gentle touchdown with the gear out.
fn land(frame: &mut TelemetryStreamResponse, t: f32) {
    let height = 2_000.0 * (1.0 - t).powi(3) + 2.0;
    let climb = -6_000.0 * (1.0 - t).powi(2) / 30.0;
    let ship = frame.vehicle.as_mut().and_then(|v| v.state.as_mut());
    let Some(ship) = ship else { return };
    ship.quantum_travel = Some(VehicleQuantumTravel {
        state: QuantumTravelState::Idle as i32,
        ..Default::default()
    });
    if let Some(flight) = &mut ship.flight {
        let gear = if t > 0.75 {
            VehicleComponentDeploymentState::Deployed
        } else {
            VehicleComponentDeploymentState::Retracted
        };
        flight.state = Some(VehicleFlightState {
            gear: Some(gear as i32),
            ..Default::default()
        });
        if let Some(now) = &mut flight.instruments {
            now.radar_altitude = height;
            now.altitude = Some(height + 340.0);
            now.vertical_speed_indicator = climb;
            now.speed = climb.hypot(120.0 * (1.0 - t));
            now.heading = 330.0 + 60.0 * t;
        }
    }
}

/// Climbs steadily to 15 km.
fn take_off(frame: &mut TelemetryStreamResponse, t: f32) {
    land(frame, 0.0);
    let ship = frame.vehicle.as_mut().and_then(|v| v.state.as_mut());
    let flight = ship.and_then(|ship| ship.flight.as_mut());
    if let Some(now) = flight.and_then(|flight| flight.instruments.as_mut()) {
        now.radar_altitude = 15_000.0 * t + 2.0;
        now.altitude = Some(now.radar_altitude + 340.0);
        now.vertical_speed_indicator = 500.0;
        now.speed = 620.0;
    }
}

#[tokio::main]
async fn main() {
    const STEPS: u32 = 600;
    let on_foot = std::env::args().any(|arg| arg == "on-foot");
    let in_nine_minutes = SystemTime::now() + Duration::from_secs(9 * 60);
    let ends_at = in_nine_minutes
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as i64);
    let mut frames: Vec<_> = (0..STEPS).map(|step| frame(step, STEPS, ends_at)).collect();
    for (step, frame) in frames.iter_mut().enumerate() {
        // Hungry work: enough to show how long the food and water will last.
        let seconds = step as f32 / 20.0;
        let vitals = frame.actor.as_mut().and_then(|a| a.vitals.as_mut());
        if let Some(vitals) = vitals {
            vitals.hunger = gauge(80.0 - seconds * 0.008, 100.0);
            vitals.thirst = gauge(60.0 - seconds * 0.03, 100.0);
        }
    }
    if on_foot {
        frames.iter_mut().for_each(|frame| frame.vehicle = None);
    }
    if std::env::args().any(|arg| arg == "no-contract") {
        for frame in &mut frames {
            let actor = frame.actor.as_mut().and_then(|a| a.state.as_mut());
            if let Some(actor) = actor {
                actor.tracked_contract = None;
            }
        }
    }
    if std::env::args().any(|arg| arg == "landing") {
        for (step, frame) in frames.iter_mut().enumerate() {
            land(frame, step as f32 / STEPS as f32);
        }
    }
    if std::env::args().any(|arg| arg == "takeoff") {
        for (step, frame) in frames.iter_mut().enumerate() {
            take_off(frame, step as f32 / STEPS as f32);
        }
    }
    let mock = MockServer::builder()
        .frames(frames)
        .interval(Duration::from_millis(50))
        .passphrase("fake")
        .start()
        .await;
    println!("Fake game running. In another terminal:\n");
    println!(
        "SC_TELEMETRY_ADDR={} SC_TELEMETRY_PASSPHRASE=fake cargo run --release -p sc-ui -- ui",
        mock.addr()
    );
    std::future::pending::<()>().await;
}
