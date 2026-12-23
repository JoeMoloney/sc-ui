//! Every objective of the contracts in the game's log. The telemetry names only the top one.

use sc_telemetry_proto::v1::ContractDetails;

use crate::{
    log::Notice,
    steps::{without_count, State, Step},
};

struct Mission {
    id: String,
    title: String,
    /// Objective ids, in the order of `steps`.
    ids: Vec<String>,
    steps: Vec<Step>,
    ended: bool,
}

#[derive(Default)]
pub struct Missions(Vec<Mission>);

impl Missions {
    pub fn notice(&mut self, notice: &Notice) {
        // Notices about anything but a contract carry an id of zeros.
        if notice.mission.bytes().all(|b| b == b'0' || b == b'-') {
            return;
        }
        let Some((kind, text)) = notice.text.split_once(": ") else {
            return;
        };
        let text = text.trim_end_matches([':', ' ']);
        if kind == "Contract Accepted" {
            self.0.retain(|mission| mission.id != notice.mission);
            self.0.push(Mission {
                id: notice.mission.clone(),
                title: text.to_owned(),
                ids: Vec::new(),
                steps: Vec::new(),
                ended: false,
            });
            return;
        }
        let state = match kind {
            "New Objective" => State::Open,
            "Objective Complete" => State::Done,
            "Objective Failed" => State::Failed,
            "Objective Withdrawn" => State::Withdrawn,
            _ => return,
        };
        let Some(mission) = self.0.iter_mut().find(|m| m.id == notice.mission) else {
            return;
        };
        let step = Step {
            text: text.to_owned(),
            state,
        };
        match mission.ids.iter().position(|id| *id == notice.objective) {
            Some(index) => mission.steps[index] = step,
            None => {
                mission.ids.push(notice.objective.clone());
                mission.steps.push(step);
            }
        }
    }

    pub fn ended(&mut self, id: &str) {
        if let Some(mission) = self.0.iter_mut().find(|mission| mission.id == id) {
            mission.ended = true;
        }
    }

    /// The objectives of the tracked contract, with the current one first among those still open.
    /// `None` when the log doesn't have it, or has several that could be it.
    pub fn steps_of(&self, details: &ContractDetails) -> Option<Vec<Step>> {
        let title = plain(&details.title);
        let current = details.current_objective.as_ref().map(|o| o.text.as_str());
        let is_current = |step: &Step| {
            current.is_some_and(|text| {
                plain(&without_count(text)) == plain(&without_count(&step.text))
            })
        };
        // The two sources share no id, so go by the title and the current objective.
        let fits = |mission: &&Mission| {
            plain(&mission.title) == title
                && !mission.steps.is_empty()
                && (current.is_none() || mission.steps.iter().any(is_current))
        };
        let mut active = self.0.iter().filter(|m| !m.ended).filter(fits);
        let mission = match (active.next(), active.next()) {
            (Some(only), None) => only,
            (Some(_), Some(_)) => return None,
            // Leaving the game ends a contract in the log that can still be there on return.
            (None, _) => self.0.iter().rev().find(fits)?,
        };

        let mut steps: Vec<Step> = mission
            .steps
            .iter()
            .filter(|step| step.state != State::Withdrawn)
            .cloned()
            .collect();
        for step in &mut steps {
            if is_current(step) {
                // The telemetry keeps the count in the text up to date.
                step.text = current.unwrap_or_default().to_owned();
                step.state = State::Current;
            }
        }
        steps.sort_by_key(|step| match step.state {
            State::Current => 0,
            State::Open => 1,
            State::Failed => 2,
            State::Done | State::Withdrawn => 3,
        });
        Some(steps)
    }
}

fn plain(text: &str) -> String {
    let words: Vec<_> = text.split_whitespace().collect();
    words.join(" ").trim_end_matches(':').to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::log::Findings;
    use sc_telemetry_proto::v1::ContractObjective;

    const A: &str = "80a0e6cc-3401-43b1-8a46-5830531596a0";
    const B: &str = "e707a9ac-f4a6-45dd-957f-a792d514a22f";

    fn notice(text: &str, mission: &str, objective: &str) -> String {
        format!("<2026-12-22T23:13:53.000Z> [Notice] <SHUDEvent_OnNotification> Added notification \"{text}: \" [5] to queue. New queue size: 1, MissionId: [{mission}], ObjectiveId: [{objective}] [Team_X]")
    }

    fn courier(log: &mut Findings, mission: &str) {
        for (text, objective) in [
            ("Contract Accepted: COURIER NEEDED: SUPPLY", ""),
            ("New Objective: Collect Food From Levski", "pickup_0"),
            ("New Objective: Deliver 0/3 Food To Rayari", "dropoff_0"),
            ("New Objective: Deliver Package To Hub", "dropoff_1"),
        ] {
            log.line(&notice(text, mission, objective));
        }
    }

    fn details(current: &str) -> ContractDetails {
        ContractDetails {
            title: "COURIER NEEDED: SUPPLY".to_owned(),
            current_objective: Some(ContractObjective {
                text: current.to_owned(),
            }),
            ..Default::default()
        }
    }

    fn list(log: &Findings, current: &str) -> Option<Vec<(String, State)>> {
        let steps = log.missions.steps_of(&details(current))?;
        Some(steps.into_iter().map(|s| (s.text, s.state)).collect())
    }

    #[test]
    fn every_objective_is_listed_with_the_current_one_first() {
        let mut log = Findings::default();
        courier(&mut log, A);
        // The game splits this notice over two lines.
        log.line("<2026-12-22T23:31:44.600Z> [Notice] <SHUDEvent_OnNotification> Added notification \"Objective Complete: Collect Food From Levski");
        log.line(&format!("<2026-12-22T23:31:44.600Z> : \" [9] to queue. New queue size: 1, MissionId: [{A}], ObjectiveId: [pickup_0] [Team_X]"));
        let expected = [
            ("Deliver 2/3 Food To Rayari", State::Current),
            ("Deliver Package To Hub", State::Open),
            ("Collect Food From Levski", State::Done),
        ]
        .map(|(text, state)| (text.to_owned(), state));
        assert_eq!(
            list(&log, "Deliver 2/3 Food To Rayari"),
            Some(expected.to_vec())
        );
    }

    #[test]
    fn a_finished_contract_gives_way_to_its_repeat() {
        let mut log = Findings::default();
        courier(&mut log, A);
        log.line(&notice(
            "Objective Complete: Deliver Package To Hub",
            A,
            "dropoff_1",
        ));
        log.line(&format!("<2026-12-23T12:12:13.170Z> [Notice] <EndMission> Ending mission for player. MissionId[{A}] Player[X]"));
        courier(&mut log, B);
        let steps = list(&log, "Collect Food From Levski").expect("the repeat");
        assert!(steps.iter().all(|(_, state)| *state != State::Done));
    }

    #[test]
    fn an_unknown_or_ambiguous_contract_gives_no_list() {
        let mut log = Findings::default();
        assert_eq!(list(&log, "Collect Food From Levski"), None);
        courier(&mut log, A);
        assert_eq!(list(&log, "Something else"), None);
        courier(&mut log, B);
        assert_eq!(list(&log, "Collect Food From Levski"), None);
    }
}
