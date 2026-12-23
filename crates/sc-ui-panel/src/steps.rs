//! Remembers contract objectives. The game names only the current one, so the list grows with it.

use sc_telemetry_client::TrackedContract;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Open,
    Current,
    Done,
    Failed,
    Withdrawn,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub text: String,
    pub state: State,
}

#[derive(Default)]
pub struct Steps {
    contract: (String, String),
    completed: u32,
    current: Option<usize>,
    pub seen: Vec<Step>,
}

impl Steps {
    pub fn follow(&mut self, tracked: Option<&TrackedContract>) {
        let Some(tracked) = tracked else {
            *self = Self::default();
            return;
        };
        let Some(details) = &tracked.details else {
            return;
        };
        let contract = (details.contract_id.clone(), details.title.clone());
        // A lower count means the same contract was taken again.
        if contract != self.contract || details.objectives_completed < self.completed {
            *self = Self {
                contract,
                completed: details.objectives_completed,
                ..Self::default()
            };
        }

        let now = details.current_objective.as_ref().map(|o| o.text.as_str());
        let found = now.and_then(|text| {
            let same = |step: &Step| without_count(&step.text) == without_count(text);
            self.seen.iter().position(same)
        });
        if details.objectives_completed > self.completed {
            // The count alone doesn't say which one is done: it is the last one, if it has gone.
            if let Some(last) = self.current.filter(|last| Some(*last) != found) {
                self.seen[last].state = State::Done;
            }
            self.completed = details.objectives_completed;
        }
        if let Some(last) = self
            .current
            .filter(|last| self.seen[*last].state == State::Current)
        {
            self.seen[last].state = State::Open;
        }
        self.current = match (now, found) {
            (Some(text), Some(index)) => {
                self.seen[index] = Step {
                    text: text.to_owned(),
                    state: State::Current,
                };
                Some(index)
            }
            (Some(text), None) => {
                self.seen.push(Step {
                    text: text.to_owned(),
                    state: State::Current,
                });
                Some(self.seen.len() - 1)
            }
            (None, _) => None,
        };
    }
}

/// The text with counts such as `3/5` blanked, so progress doesn't look like a new objective.
pub fn without_count(text: &str) -> String {
    let is_count = |word: &str| {
        let number = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
        word.trim_matches(|c: char| !c.is_ascii_digit())
            .split_once('/')
            .is_some_and(|(have, need)| number(have) && number(need))
    };
    text.split_whitespace()
        .map(|word| if is_count(word) { "#" } else { word })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use sc_telemetry_proto::v1::{ContractDetails, ContractObjective};

    fn tracked(title: &str, completed: u32, text: Option<&str>) -> TrackedContract {
        TrackedContract {
            revision: 1,
            details_revision: 1,
            details: Some(
                ContractDetails {
                    title: title.to_owned(),
                    objectives_completed: completed,
                    objectives_total: 4,
                    current_objective: text.map(|text| ContractObjective {
                        text: text.to_owned(),
                    }),
                    ..Default::default()
                }
                .into(),
            ),
        }
    }

    fn list(steps: &Steps) -> Vec<(&str, bool)> {
        steps
            .seen
            .iter()
            .map(|s| (s.text.as_str(), s.state == State::Done))
            .collect()
    }

    #[test]
    fn objectives_are_kept_and_ticked_off() {
        let mut steps = Steps::default();
        steps.follow(Some(&tracked("Haul", 0, Some("Collect 0/2 boxes"))));
        steps.follow(Some(&tracked("Haul", 0, Some("Collect 1/2 boxes"))));
        assert_eq!(list(&steps), [("Collect 1/2 boxes", false)]);
        steps.follow(Some(&tracked("Haul", 1, Some("Go to HUR-L1"))));
        steps.follow(Some(&tracked("Haul", 2, Some("Go to HUR-L2"))));
        assert_eq!(
            list(&steps),
            [
                ("Collect 1/2 boxes", true),
                ("Go to HUR-L1", true),
                ("Go to HUR-L2", false)
            ]
        );
        assert_eq!(steps.seen[2].state, State::Current);
        steps.follow(Some(&tracked("Haul", 3, None)));
        assert!(steps.seen.iter().all(|step| step.state == State::Done));
    }

    #[test]
    fn a_change_without_a_completion_ticks_nothing() {
        let mut steps = Steps::default();
        steps.follow(Some(&tracked("Haul", 0, Some("Collect"))));
        steps.follow(Some(&tracked("Haul", 0, Some("Escape"))));
        assert_eq!(list(&steps), [("Collect", false), ("Escape", false)]);
    }

    #[test]
    fn another_contract_or_none_starts_again() {
        let mut steps = Steps::default();
        steps.follow(Some(&tracked("Haul", 1, Some("Deliver"))));
        steps.follow(Some(&tracked("Bounty", 1, Some("Find the target"))));
        assert_eq!(list(&steps), [("Find the target", false)]);
        steps.follow(Some(&tracked("Bounty", 0, Some("Travel"))));
        assert_eq!(list(&steps), [("Travel", false)]);
        steps.follow(None);
        assert!(steps.seen.is_empty());
    }
}
