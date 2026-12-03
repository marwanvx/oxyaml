//! A cached document must leave the shared validator in the same state as a real traversal.

use std::sync::Arc;

use oxyaml_syntax::Ast;

use super::{Problem, RegexCache, Slot, Validator};

// Bound copies of the schema-sized state even when documents keep changing the shared slots.
const MAX_RECORDED_CHANGES: usize = 8;

#[derive(Clone, Debug)]
struct State {
    slot_of: Arc<Vec<u32>>,
    slots: Arc<Vec<Slot>>,
    regexes: RegexCache,
}

impl State {
    fn matches(&self, validator: &Validator<'_>) -> bool {
        same(&self.slot_of, &validator.slot_of)
            && same(&self.slots, &validator.slots)
            && self.regexes.same_patterns(&validator.regexes)
    }

    fn capture(validator: &Validator<'_>) -> Self {
        Self {
            slot_of: Arc::clone(&validator.slot_of),
            slots: Arc::clone(&validator.slots),
            regexes: validator.regexes.clone(),
        }
    }

    fn restore(&self, validator: &mut Validator<'_>) {
        validator.slot_of = Arc::clone(&self.slot_of);
        validator.slots = Arc::clone(&self.slots);
        validator.regexes = self.regexes.clone();
    }
}

fn same<T: PartialEq>(a: &Arc<T>, b: &Arc<T>) -> bool {
    Arc::ptr_eq(a, b) || a == b
}

/// Effects of validating one YAML document on the shared schema state and work budget.
#[derive(Debug)]
pub struct ValidationReplay {
    before: State,
    after: Option<State>,
    root_url: Option<Arc<str>>,
    budget_added: u64,
    steps_spent: u64,
    limit_hit: bool,
}

impl Validator<'_> {
    /// Validates one document and records its effects if a later pass can replay them.
    pub fn validate_recorded(&mut self, ast: &Ast) -> (Vec<Problem>, Option<ValidationReplay>) {
        if self.recorded_changes >= MAX_RECORDED_CHANGES {
            return (self.validate(ast), None);
        }
        let before = State::capture(self);
        let budget = self.step_budget;
        let steps = self.steps;
        let previous_limit = std::mem::take(&mut self.limit_hit);
        let problems = self.validate(ast);
        let document_limit = self.limit_hit;
        self.limit_hit |= previous_limit;
        let after = if before.matches(self) {
            before.restore(self);
            None
        } else {
            self.recorded_changes += 1;
            Some(State::capture(self))
        };
        // A budget-truncated run can depend on the exact point where the prior documents left off.
        let replay = (self.steps < self.step_budget).then(|| ValidationReplay {
            before,
            after,
            root_url: self.root_url.clone(),
            budget_added: self.step_budget - budget,
            steps_spent: self.steps - steps,
            limit_hit: document_limit,
        });
        (problems, replay)
    }

    /// Replays a result for the same document and schema when the shared state and budget allow it.
    pub fn reuse_validation(&mut self, replay: &ValidationReplay) -> bool {
        let budget = self.step_budget.saturating_add(replay.budget_added);
        let steps = self.steps.saturating_add(replay.steps_spent);
        if self.recorded_changes >= MAX_RECORDED_CHANGES
            || steps >= budget
            || self.root_url != replay.root_url
            || !replay.before.matches(self)
        {
            return false;
        }
        if let Some(after) = &replay.after {
            self.recorded_changes += 1;
            after.restore(self);
        } else {
            replay.before.restore(self);
        }
        self.step_budget = budget;
        self.steps = steps;
        self.limit_hit |= replay.limit_hit;
        true
    }
}
