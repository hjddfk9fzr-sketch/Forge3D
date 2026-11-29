//! Embedded scenes and the runtime scene switcher.
use crate::{
    controls::InputControls,
    progress::Progress,
    runtime::{Playback, Scene},
    scripting::Effect,
};
use macroquad::prelude::Vec2;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub(crate) fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 80
        && id
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Game {
    pub start: String,
    #[serde(skip)]
    pub rust_source: Option<std::path::PathBuf>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub prefabs: BTreeMap<String, Scene>,
    pub scenes: BTreeMap<String, Scene>,
}

impl Game {
    pub fn single(scene: Scene) -> Self {
        Self {
            prefabs: BTreeMap::new(),
            rust_source: None,
            start: "main".into(),
            scenes: BTreeMap::from([("main".into(), scene)]),
        }
    }

    pub fn validate_components(&self) -> Result<(), String> {
        self.validate_schemas(crate::workshop::component_schemas())
    }

    pub fn validate_schemas(&self, schemas: &[crate::component::Schema]) -> Result<(), String> {
        let mut errors = Vec::new();
        for (kind, entries) in [("scene", &self.scenes), ("prefab", &self.prefabs)] {
            for (id, scene) in entries {
                for object in &scene.objects {
                    for schema in schemas {
                        let Some(data) = object.components.get(&schema.name) else {
                            continue;
                        };
                        let check =
                            if schema.trigger && !object.body.as_ref().is_some_and(|b| b.sensor) {
                                Err(format!("{} needs a trigger collider", schema.name))
                            } else {
                                schema.validate(
                                    data,
                                    |s| self.scenes.contains_key(s),
                                    |p| self.prefabs.contains_key(p),
                                )
                            };
                        if let Err(error) = check {
                            errors.push(format!(
                                "{kind} '{id}', object '{}' #{}: {error}",
                                object.name, object.id
                            ));
                        }
                    }
                }
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join("\n"))
        }
    }

    pub(crate) fn visual_variables(&self) -> Result<crate::visual_logic::Variables, String> {
        let mut variables = BTreeMap::new();
        for (id, scene) in &self.scenes {
            scene
                .logic
                .validate(scene)
                .map_err(|error| format!("{id}: {error}"))?;
            for (key, value) in &scene.logic.variables {
                if variables.get(key).is_some_and(|other| other != value) {
                    return Err(format!(
                        "Visual variable '{key}' has different defaults across scenes."
                    ));
                }
                variables.insert(key.clone(), value.clone());
            }
            for action in scene.logic.rules.iter().flat_map(|rule| &rule.actions) {
                if let crate::visual_logic::Action::Scene { id: target } = action {
                    if !self.scenes.contains_key(target) {
                        return Err(format!(
                            "{id}: visual logic references missing scene '{target}'."
                        ));
                    }
                }
            }
        }
        if variables.len() > 128 {
            return Err("A game supports at most 128 visual variables.".into());
        }
        Ok(variables)
    }

    pub fn start_scene(&self) -> Result<&Scene, String> {
        self.scenes
            .get(&self.start)
            .ok_or_else(|| format!("Unknown starting scene {}.", self.start))
    }

    // The launch scene keeps its existing path so standalone exports and old
    // build snapshots continue to work.
    pub fn decode(start: &[u8], additional: Option<&[u8]>) -> Result<Self, String> {
        let start = Scene::decode(start)?;
        let Some(additional) = additional else {
            return Ok(Self::single(start));
        };
        let mut game: Self =
            serde_json::from_slice(additional).map_err(|error| error.to_string())?;
        if game.scenes.insert(game.start.clone(), start).is_some() {
            return Err("Additional scenes duplicate the starting scene.".into());
        }
        for (id, scene) in game.scenes.iter_mut().chain(&mut game.prefabs) {
            if !valid_id(id) {
                return Err(format!("Invalid scene ID {id}."));
            }
            scene.assign_ids()?;
            scene.validate()?;
        }
        Ok(game)
    }
}

pub struct GamePlayback {
    profile: crate::performance::Timing,
    logic: crate::visual_logic::Session,
    game: Game,
    current: String,
    play: Playback,
    systems: crate::gameplay::Systems,
    messages: Vec<crate::gameplay::Message>,
    errors: Vec<String>,
    progress: Progress,
    progress_changed: bool,
    sounds: Vec<String>,
}

impl GamePlayback {
    pub fn new(game: Game) -> Result<Self, String> {
        Self::with_progress(game, Progress::default())
    }

    pub fn with_progress(game: Game, progress: Progress) -> Result<Self, String> {
        Self::with_systems(game, progress, crate::workshop::game_systems())
    }

    pub fn with_systems(
        game: Game,
        progress: Progress,
        systems: crate::gameplay::Systems,
    ) -> Result<Self, String> {
        game.validate_components()?;
        let mut variables = game.visual_variables()?;
        for (key, value) in &progress.variables {
            if let Some(current) = variables
                .get_mut(key)
                .filter(|current| current.same_type(value) && value.valid())
            {
                *current = value.clone();
            }
        }
        for action in game
            .scenes
            .values()
            .flat_map(|scene| &scene.logic.rules)
            .flat_map(|rule| &rule.actions)
        {
            if let crate::visual_logic::Action::Rust { name, .. } = action {
                if !systems.has_action(name) {
                    return Err(format!("Unregistered visual action '{name}'."));
                }
            }
        }
        let play = Playback::new(game.start_scene()?.clone())?;
        Ok(Self {
            profile: Default::default(),
            logic: crate::visual_logic::Session {
                variables,
                ..Default::default()
            },
            current: game.start.clone(),
            game,
            play,
            systems,
            messages: Vec::new(),
            errors: Vec::new(),
            progress,
            progress_changed: false,
            sounds: Vec::new(),
        })
    }

    pub fn scene(&self) -> &Scene {
        self.play.scene()
    }

    pub fn raycast(
        &self,
        origin: [f32; 3],
        direction: [f32; 3],
        distance: f32,
        ignore: Option<u64>,
    ) -> Result<Option<crate::physics::RayHit>, String> {
        self.play.raycast(origin, direction, distance, ignore)
    }

    pub fn presentation(&self, id: &str) -> &crate::presentation::Presentation {
        &self.game.scenes[id].presentation
    }

    pub fn current(&self) -> &str {
        &self.current
    }

    pub fn ui_action(&mut self, button: &str) -> Result<(), String> {
        if !self.logic.paused {
            self.play.ui_action(button)?;
        } else if !self.scene().presentation.has_button(button) {
            return Err(format!("Unknown UI button '{button}'."));
        }
        if !self.scene().logic.rules.is_empty() && self.logic.buttons.len() < 64 {
            self.logic.buttons.push(button.into());
        }
        Ok(())
    }

    pub fn variables(&self) -> &crate::visual_logic::Variables {
        &self.logic.variables
    }

    pub fn logic_trace(&self) -> &[String] {
        &self.logic.trace
    }

    pub fn logic_paused(&self) -> bool {
        self.logic.paused
    }

    pub fn progress(&self) -> &Progress {
        &self.progress
    }

    pub fn take_progress_changed(&mut self) -> bool {
        std::mem::take(&mut self.progress_changed)
    }

    pub fn take_sounds(&mut self) -> Vec<String> {
        std::mem::take(&mut self.sounds)
    }

    /// Applies the first script request once per rendered frame. Each scene
    /// starts with fresh physics and script state, including when re-entered.
    pub fn tick(&mut self, movement: Vec2, dt: f32) -> bool {
        self.tick_input(movement, &InputControls::default(), dt)
    }

    pub fn profile(&self) -> crate::performance::Timing {
        self.profile
    }

    pub fn tick_input(&mut self, movement: Vec2, controls: &InputControls, dt: f32) -> bool {
        self.profile = Default::default();
        let dt = if dt.is_finite() {
            dt.clamp(0., 0.1)
        } else {
            0.
        };
        let simulate = !self.logic.paused && !self.play.has_scene_request();
        let first_collision = self.play.events().len();
        if simulate {
            self.play.tick_input(movement, controls, dt);
            self.profile = self.play.profile;
        }
        let author = std::time::Instant::now();
        if !self.scene().logic.rules.is_empty() {
            let mut logic = self.logic.clone();
            let result = logic
                .evaluate(
                    self.play.scene(),
                    crate::visual_logic::Frame {
                        input: controls,
                        collisions: &self.play.events()[first_collision..],
                        animation: if simulate {
                            self.play.animation_events()
                        } else {
                            &[]
                        },
                        dt: if simulate { dt } else { 0. },
                    },
                    &self.systems,
                )
                .and_then(|output| {
                    crate::gameplay::Systems::apply(
                        &mut self.play,
                        &self.game.prefabs,
                        &mut self.messages,
                        output.commands,
                    )?;
                    self.play.extend_effects(output.effects);
                    Ok(output.save)
                });
            match result {
                Ok(save) => {
                    self.logic = logic;
                    if save {
                        self.progress.variables.clone_from(&self.logic.variables);
                        self.progress.checkpoint = Some(self.current.clone());
                        self.progress_changed = true;
                    }
                }
                Err(error) => {
                    self.logic.buttons.clear();
                    self.logic.started = true;
                    self.logic.elapsed = logic.elapsed;
                    self.errors.push(error);
                }
            }
        }
        if simulate {
            if let Err(error) =
                self.systems
                    .tick(&mut self.play, &self.game.prefabs, &mut self.messages, dt)
            {
                self.errors.push(error);
            }
        }
        self.profile.logic += author.elapsed();
        self.sounds.clear();
        let mut next = None;
        for effect in self.play.take_effects() {
            match effect {
                Effect::Scene(id) => {
                    next.get_or_insert(id);
                }
                Effect::Save(id) => {
                    if self.game.scenes.contains_key(&id) {
                        if self.progress.checkpoint.as_deref() != Some(&id) {
                            self.progress.checkpoint = Some(id);
                            self.progress_changed = true;
                        }
                    } else {
                        self.errors
                            .push(format!("Unknown checkpoint scene '{id}'."));
                    }
                }
                Effect::Resume => {
                    if next.is_none() {
                        if let Some(id) = self
                            .progress
                            .checkpoint
                            .as_ref()
                            .filter(|id| self.game.scenes.contains_key(*id))
                        {
                            next = Some(id.clone());
                        }
                    }
                }
                sound @ (Effect::Sound(_) | Effect::AnimationSound(_)) => {
                    let (id, repeat) = match sound {
                        Effect::Sound(id) => (id, false),
                        Effect::AnimationSound(id) => (id, true),
                        _ => unreachable!(),
                    };
                    if self.scene().presentation.sounds.contains_key(&id) {
                        if self.sounds.len() < 16 && (repeat || !self.sounds.contains(&id)) {
                            self.sounds.push(id);
                        }
                    } else {
                        self.errors.push(format!("Unknown sound '{id}'."));
                    }
                }
                Effect::Volume(step) => {
                    let volume = (self.progress.volume + step).clamp(0., 1.);
                    self.progress_changed |= self.progress.volume != volume;
                    self.progress.volume = volume;
                }
            }
        }
        let Some(next) = next else {
            return false;
        };
        let result = self
            .game
            .scenes
            .get(&next)
            .ok_or_else(|| format!("Unknown scene '{next}'."))
            .and_then(|scene| Playback::new(scene.clone()));
        match result {
            Ok(play) => {
                self.errors.extend(self.play.take_script_errors());
                self.messages.clear();
                self.play = play;
                self.logic.reset_scene();
                self.current = next;
                true
            }
            Err(error) => {
                self.errors.push(error);
                false
            }
        }
    }

    pub fn take_events(&mut self) -> (Vec<crate::physics::Event>, usize) {
        self.play.take_events()
    }

    pub fn take_script_errors(&mut self) -> Vec<String> {
        self.errors.append(&mut self.play.take_script_errors());
        std::mem::take(&mut self.errors)
    }
}
