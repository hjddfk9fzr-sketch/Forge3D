//! Declarative event, condition and action nodes shared by Play and exported games.
use crate::{animation, controls, gameplay::Command, physics, runtime::Scene, scripting::Effect};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub type Variables = BTreeMap<String, Value>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum Value {
    Bool(bool),
    Integer(i32),
    Text(String),
}

impl Value {
    pub(crate) fn valid(&self) -> bool {
        !matches!(self, Self::Text(s) if s.len() > 256 || s.chars().any(char::is_control))
    }

    pub(crate) fn same_type(&self, other: &Self) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other)
    }
}

impl std::fmt::Display for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Bool(value) => value.fmt(f),
            Self::Integer(value) => value.fmt(f),
            Self::Text(value) => f.write_str(value),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Event {
    Subgraph,
    Start,
    Key {
        key: controls::Key,
    },
    Input {
        action: controls::Action,
    },
    Contact {
        object: u64,
        other: Option<u64>,
        enter: bool,
        sensor: bool,
    },
    Timer {
        seconds: f32,
    },
    Ui {
        button: String,
    },
    Animation {
        object: u64,
        marker: String,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Condition {
    pub variable: String,
    pub equals: Value,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Action {
    Call {
        id: String,
    },
    Travel {
        id: String,
        loading: String,
    },
    Preload {
        id: String,
    },
    Unload {
        id: String,
    },
    Despawn {
        object: u64,
    },
    Set {
        variable: String,
        value: Value,
    },
    Add {
        variable: String,
        amount: i32,
    },
    Visible {
        object: u64,
        visible: bool,
    },
    Position {
        object: u64,
        xyz: [f32; 3],
    },
    Animation {
        object: u64,
        clip: String,
    },
    Sound {
        cue: String,
    },
    Pause {
        paused: bool,
    },
    Save,
    Scene {
        id: String,
    },
    Rust {
        name: String,
        object: u64,
        value: Value,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    pub id: String,
    pub event: Event,
    #[serde(default)]
    pub conditions: Vec<Condition>,
    pub actions: Vec<Action>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Graph {
    pub variables: Variables,
    pub rules: Vec<Rule>,
}

impl Graph {
    pub fn is_empty(&self) -> bool {
        self.rules.is_empty() && self.variables.is_empty()
    }

    pub fn validate(&self, scene: &Scene) -> Result<(), String> {
        use crate::game::valid_id;
        if self.rules.len() > 128
            || self.variables.len() > 128
            || self
                .variables
                .iter()
                .any(|(id, value)| !valid_id(id) || !value.valid())
        {
            return Err("Invalid visual logic variables or rule count.".into());
        }
        let object = |id| scene.objects.iter().find(|o| o.id == id && id != 0);
        let clip = |id, name| {
            object(id)
                .and_then(|o| match o.shape {
                    crate::runtime::Shape::Model(index) => scene.models.get(index),
                    _ => None,
                })
                .and_then(|model| model.animation_clip(name))
        };
        let variable = |id: &str, value: &Value| {
            value.valid() && self.variables.get(id).is_some_and(|v| v.same_type(value))
        };
        let mut ids = BTreeSet::new();
        for rule in &self.rules {
            let valid_event = match &rule.event {
                Event::Contact {
                    object: id,
                    other,
                    sensor,
                    ..
                } => {
                    object(*id).is_some_and(|o| {
                        if scene.canvas2d.is_some() {
                            o.body2d.as_ref().is_some_and(|body| (body.kind == crate::canvas2d::BodyKind::Sensor) == *sensor)
                        } else {
                            o.body.as_ref().is_some_and(|body| body.sensor == *sensor)
                        }
                    }) && other.is_none_or(|id| object(id).is_some())
                }
                Event::Animation { object: id, marker } => object(*id).is_some_and(|o| {
                    if scene.timeline.as_ref().is_some_and(|t|t.cues.iter().any(|(_,c)|matches!(c,crate::cinematic::Cue::Event{object,name} if object==id && name==marker))){return true}
                    if marker.is_empty() {
                        return false;
                    }
                    let crate::runtime::Shape::Model(index) = o.shape else {
                        return false;
                    };
                    scene
                        .models
                        .get(index)
                        .and_then(|m| m.rig.as_ref())
                        .is_some_and(|rig| {
                            rig.clips.iter().any(|clip| {
                                o.animation_markers
                                    .get(&clip.name)
                                    .unwrap_or(&clip.markers)
                                    .iter()
                                    .any(|m| &m.name == marker)
                            })
                        })
                }),
                Event::Timer { seconds } => (0.01..=3600.).contains(seconds),
                Event::Ui { button } => scene.presentation.has_button(button),
                _ => true,
            };
            let valid_actions = rule.actions.iter().all(|action| match action {
                Action::Call { id } => {
                    !matches!(rule.event, Event::Subgraph)
                        && self
                            .rules
                            .iter()
                            .any(|r| r.id == *id && r.event == Event::Subgraph)
                }
                Action::Despawn { object: id } => object(*id).is_some(),
                Action::Preload { id } | Action::Unload { id } => valid_id(id),
                Action::Travel { id, loading } => {
                    valid_id(id) && valid_id(loading) && id != loading
                }
                Action::Set {
                    variable: id,
                    value,
                } => variable(id, value),
                Action::Add { variable: id, .. } => {
                    matches!(self.variables.get(id), Some(Value::Integer(_)))
                }
                Action::Visible { object: id, .. } => object(*id).is_some(),
                Action::Position { object: id, xyz } => {
                    object(*id).is_some() && xyz.iter().all(|v| v.abs() <= 100_000.)
                }
                Action::Animation {
                    object: id,
                    clip: name,
                } => clip(*id, name).is_some(),
                Action::Sound { cue } => scene.presentation.sounds.contains_key(cue),
                Action::Scene { id } => valid_id(id),
                Action::Rust {
                    name,
                    object: id,
                    value,
                } => {
                    !name.is_empty()
                        && name.len() <= 80
                        && name
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
                        && object(*id).is_some()
                        && value.valid()
                }
                _ => true,
            });
            if !valid_id(&rule.id)
                || !ids.insert(&rule.id)
                || !valid_event
                || !valid_actions
                || rule.conditions.len() > 16
                || rule.actions.is_empty()
                || rule.actions.len() > 16
                || rule
                    .conditions
                    .iter()
                    .any(|c| !variable(&c.variable, &c.equals))
            {
                return Err(format!(
                    "Visual logic rule '{}': check event, typed variables, object IDs and actions.",
                    rule.id
                ));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Default)]
pub(crate) struct Session {
    pub variables: Variables,
    pub paused: bool,
    pub started: bool,
    pub elapsed: f32,
    pub buttons: Vec<String>,
    pub trace: Vec<String>,
}

pub(crate) struct Frame<'a> {
    pub input: &'a controls::InputControls,
    pub collisions: &'a [physics::Event],
    pub animation: &'a [animation::Event],
    pub dt: f32,
}

#[derive(Default)]
pub(crate) struct ResultNodes {
    pub commands: Vec<Command>,
    pub effects: Vec<Effect>,
    pub save: bool,
}

impl Session {
    pub fn reset_scene(&mut self) {
        self.started = false;
        self.elapsed = 0.;
        self.paused = false;
        self.buttons.clear();
        self.trace.clear();
    }

    pub fn candidates(&mut self, scene: &Scene, frame: Frame<'_>) -> Vec<usize> {
        let mut candidates = Vec::new();
        let start = !self.started;
        let before = self.elapsed;
        self.started = true;
        if !self.paused {
            self.elapsed += frame.dt;
        }
        let buttons = std::mem::take(&mut self.buttons);
        for (index, rule) in scene.logic.rules.iter().enumerate() {
            let matches = match &rule.event {
                Event::Start => start,
                Event::Subgraph => false,
                Event::Key { key } => frame.input.pressed.contains(key),
                Event::Input { action } => scene.bindings.pressed(*action, frame.input),
                Event::Ui { button } => buttons.contains(button),
                Event::Timer { seconds } => before < *seconds && self.elapsed >= *seconds,
                Event::Animation { object, marker } => frame
                    .animation
                    .iter()
                    .any(|event| event.object_id == *object && event.name == *marker),
                Event::Contact {
                    object,
                    other,
                    enter,
                    sensor,
                } => frame.collisions.iter().any(|event| {
                    event.kind
                        == match (*sensor, *enter) {
                            (true, true) => physics::EventKind::TriggerEnter,
                            (true, false) => physics::EventKind::TriggerExit,
                            (false, true) => physics::EventKind::CollisionEnter,
                            (false, false) => physics::EventKind::CollisionExit,
                        }
                        && ((event.a == *object && other.is_none_or(|id| event.b == id))
                            || (event.b == *object && other.is_none_or(|id| event.a == id)))
                }),
            };
            if matches {
                candidates.push(index);
            }
        }
        candidates
    }

    pub fn eligible(&self, rule: &Rule) -> bool {
        rule.conditions
            .iter()
            .all(|c| self.variables.get(&c.variable) == Some(&c.equals))
    }

    pub fn execute(
        &mut self,
        rule: &Rule,
        scene: &Scene,
        systems: &crate::gameplay::Systems,
        output: &mut ResultNodes,
    ) -> Result<(), String> {
        for action in &rule.actions {
            match action {
                Action::Call { id } => {
                    let sub = scene
                        .logic
                        .rules
                        .iter()
                        .find(|r| &r.id == id && r.event == Event::Subgraph)
                        .ok_or_else(|| format!("Unknown subgraph '{id}'."))?;
                    if self.eligible(sub) {
                        self.execute(sub, scene, systems, output)?;
                    }
                }
                Action::Preload { id } => output.effects.push(Effect::Preload(id.clone())),
                Action::Unload { id } => output.effects.push(Effect::Unload(id.clone())),
                Action::Travel { id, loading } => output
                    .effects
                    .push(Effect::Travel(id.clone(), loading.clone())),
                Action::Despawn { object } => output.commands.push(Command::Despawn(*object)),
                Action::Set { variable, value } => {
                    self.variables.insert(variable.clone(), value.clone());
                }
                Action::Add { variable, amount } => {
                    if let Some(Value::Integer(value)) = self.variables.get_mut(variable) {
                        *value = value.saturating_add(*amount);
                    }
                }
                Action::Visible { object, visible } => output.commands.push(Command::SetVisible {
                    id: *object,
                    visible: *visible,
                }),
                Action::Position { object, xyz } => output.commands.push(Command::SetPosition {
                    id: *object,
                    position: *xyz,
                }),
                Action::Animation { object, clip } => {
                    output.commands.push(Command::PlayAnimation {
                        id: *object,
                        clip: clip.clone(),
                    })
                }
                Action::Sound { cue } => output.effects.push(Effect::Sound(cue.clone())),
                Action::Scene { id } => output.effects.push(Effect::Scene(id.clone())),
                Action::Pause { paused } => self.paused = *paused,
                Action::Save => output.save = true,
                Action::Rust {
                    name,
                    object,
                    value,
                } => systems.run_action(name, scene, *object, value, &mut output.commands)?,
            }
        }
        Ok(())
    }
}
