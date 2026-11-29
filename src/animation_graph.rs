//! Ordered animation state transitions evaluated once per simulation step.
use crate::{animation::Player, runtime::Model};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Condition {
    Moving,
    Idle,
    Grounded,
    Airborne,
    Always,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub name: String,
    pub clip: String,
    pub looping: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Transition {
    pub from: usize,
    pub to: usize,
    pub when: Condition,
    pub blend: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Graph {
    pub initial: usize,
    pub states: Vec<State>,
    pub transitions: Vec<Transition>,
}

impl Graph {
    pub(crate) fn validate(&self, model: Option<&Model>) -> bool {
        let Some(model) = model else { return false };
        self.states.len() <= 64
            && self.initial < self.states.len()
            && self.transitions.len() <= 256
            && self
                .states
                .iter()
                .all(|s| !s.name.trim().is_empty() && model.animation_clip(&s.clip).is_some())
            && self.transitions.iter().all(|t| {
                t.from != t.to
                    && t.from < self.states.len()
                    && t.to < self.states.len()
                    && (0. ..=crate::animation::MAX_BLEND_SECONDS).contains(&t.blend)
            })
    }

    pub(crate) fn advance(
        &self,
        current: Option<usize>,
        moving: bool,
        grounded: bool,
    ) -> (usize, f32) {
        let Some(current) = current else {
            return (self.initial, 0.);
        };
        self.transitions
            .iter()
            .find(|t| {
                t.from == current
                    && match t.when {
                        Condition::Moving => moving,
                        Condition::Idle => !moving,
                        Condition::Grounded => grounded,
                        Condition::Airborne => !grounded,
                        Condition::Always => true,
                    }
            })
            .map_or((current, 0.), |t| (t.to, t.blend))
    }

    pub(crate) fn player(&self, state: usize) -> Player {
        Player {
            clip: self.states[state].clip.clone(),
            looping: self.states[state].looping,
            ..Player::default()
        }
    }
}
