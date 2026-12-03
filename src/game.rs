//! Embedded scenes and the runtime scene switcher.
use crate::{
    controls::InputControls,
    progress::Progress,
    runtime::{Playback, Scene},
    scripting::Effect,
};
use macroquad::prelude::Vec2;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{mpsc, Arc};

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
                use crate::visual_logic::Action;
                for target in match action {
                    Action::Scene { id } | Action::Preload { id } | Action::Unload { id } => {
                        vec![id]
                    }
                    Action::Travel { id, loading } => vec![id, loading],
                    _ => vec![],
                } {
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

struct DebugFrame {
    rules: VecDeque<usize>,
    dt: f32,
    simulate: bool,
}

pub struct GamePlayback {
    breakpoints: BTreeSet<(String, String)>,
    suspended: Option<DebugFrame>,
    resume: Option<bool>,
    stop_at_next_rule: bool,
    packed: BTreeMap<String, (Arc<[u8]>, crate::presentation::Presentation)>,
    loads: BTreeMap<String, mpsc::Receiver<Result<Scene, String>>>,
    destination: Option<String>,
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
        mut game: Game,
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
        let targets: BTreeSet<_> = game
            .scenes
            .values()
            .flat_map(|s| &s.logic.rules)
            .flat_map(|r| &r.actions)
            .filter_map(|a| match a {
                crate::visual_logic::Action::Travel { id, .. }
                | crate::visual_logic::Action::Preload { id } => Some(id.clone()),
                _ => None,
            })
            .collect();
        let mut packed = BTreeMap::new();
        for id in targets {
            let scene = game
                .scenes
                .remove(&id)
                .ok_or_else(|| format!("Unknown scene '{id}'."))?;
            let bytes = serde_json::to_vec(&scene).map_err(|e| e.to_string())?;
            packed.insert(id, (Arc::from(bytes), scene.presentation));
        }
        Ok(Self {
            breakpoints: Default::default(),
            suspended: None,
            resume: None,
            stop_at_next_rule: false,
            packed,
            loads: Default::default(),
            destination: None,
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

    pub fn sweep(&self,shape:crate::physics::SweepShape,origin:[f32;3],motion:[f32;3],ignore:Option<u64>)->Result<Option<crate::physics::RayHit>,String>{
        self.play.sweep(shape,origin,motion,ignore)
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
        self.packed
            .get(id)
            .map(|p| &p.1)
            .unwrap_or_else(|| &self.game.scenes[id].presentation)
    }

    pub fn current(&self) -> &str {
        &self.current
    }

    pub fn ui_action(&mut self, button: &str) -> Result<(), String> {
        if self.suspended.is_some() || self.destination.is_some() {
            return Ok(());
        }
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
        if self.suspended.is_some() {
            return self
                .resume
                .take()
                .is_some_and(|single| self.resume_rules(single));
        }
        if let Some(id) = self.destination.clone() {
            match self.loads[&id].try_recv() {
                Ok(result) => {
                    self.destination = None;
                    self.loads.remove(&id);
                    return self.activate(id, result);
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.destination = None;
                    self.loads.remove(&id);
                    self.errors.push(format!("Loader stopped for '{id}'."));
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
            return false;
        }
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
        let in_sequence = simulate && self.play.sequence_frame;
        let simulate = simulate && !in_sequence;
        let author = std::time::Instant::now();
        if self.scene().logic.rules.is_empty() {
            return self.finish_frame(dt, simulate, author);
        }
        let mut logic = self.logic.clone();
        let rules = if in_sequence {
            logic.buttons.clear();
            self.play.animation_events().iter().flat_map(|event|
                self.scene().logic.rules.iter().enumerate().filter_map(move |(i,r)|
                    matches!(&r.event,crate::visual_logic::Event::Animation{object,marker} if *object==event.object_id && marker==&event.name).then_some(i))
            ).collect()
        } else {
            logic.candidates(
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
            )
        };
        let mut frame = DebugFrame {
            rules: rules.into(),
            simulate,
            dt,
        };
        std::mem::swap(&mut self.logic, &mut logic);
        let mut output = crate::visual_logic::ResultNodes::default();
        let mut trace = Vec::new();
        while let Some(&i) = frame.rules.front() {
            let rule = &self.scene().logic.rules[i];
            if self.logic.eligible(rule)
                && (self.stop_at_next_rule
                    || (!self.breakpoints.is_empty()
                        && self
                            .breakpoints
                            .contains(&(self.current.clone(), rule.id.clone()))))
            {
                self.stop_at_next_rule = false;
                if let Err(e) = self.commit_rules(output, trace) {
                    logic.started = true;
                    logic.elapsed = self.logic.elapsed;
                    logic.buttons.clear();
                    self.logic = logic;
                    self.errors.push(e);
                    return self.finish_frame(dt, simulate, author);
                }
                self.suspended = Some(frame);
                return false;
            }
            frame.rules.pop_front();
            if let Err(e) = self.run_rule(i, &mut output, &mut trace) {
                logic.started = true;
                logic.elapsed = self.logic.elapsed;
                logic.buttons.clear();
                self.logic = logic;
                self.errors.push(e);
                return self.finish_frame(dt, simulate, author);
            }
        }
        if let Err(e) = self.commit_rules(output, trace) {
            logic.started = true;
            logic.elapsed = self.logic.elapsed;
            logic.buttons.clear();
            self.logic = logic;
            self.errors.push(e);
        }
        self.finish_frame(dt, simulate, author)
    }

    fn run_rule(
        &mut self,
        i: usize,
        output: &mut crate::visual_logic::ResultNodes,
        trace: &mut Vec<String>,
    ) -> Result<(), String> {
        let scene = self.play.scene();
        let rule = &scene.logic.rules[i];
        if self.logic.eligible(rule) {
            self.logic
                .execute(rule, scene, &self.systems, output)
                .map_err(|e| format!("Rule '{}': {e}", rule.id))?;
            trace.push(rule.id.clone());
        }
        Ok(())
    }

    fn commit_rules(
        &mut self,
        output: crate::visual_logic::ResultNodes,
        trace: Vec<String>,
    ) -> Result<(), String> {
        crate::gameplay::Systems::apply(
            &mut self.play,
            &self.game.prefabs,
            &mut self.messages,
            output.commands,
        )?;
        self.play.extend_effects(output.effects);
        if !trace.is_empty() {
            self.logic.trace = trace;
        }
        if output.save {
            self.progress.variables.clone_from(&self.logic.variables);
            self.progress.checkpoint = Some(self.current.clone());
            self.progress_changed = true;
        }
        Ok(())
    }

    pub fn breakpoint(&mut self, scene: &str, rule: &str, enabled: bool) {
        let key = (scene.to_owned(), rule.to_owned());
        if enabled {
            self.breakpoints.insert(key);
        } else {
            self.breakpoints.remove(&key);
        }
    }

    pub fn stopped_rule(&self) -> Option<&str> {
        let i = self.suspended.as_ref()?.rules.front()?;
        Some(&self.scene().logic.rules[*i].id)
    }

    pub fn request_resume(&mut self, single: bool) {
        if self.suspended.is_some() {
            self.resume = Some(single);
        }
    }

    fn resume_rules(&mut self, single: bool) -> bool {
        let Some(mut frame) = self.suspended.take() else {
            return false;
        };
        let mut executed = false;
        while let Some(&i) = frame.rules.front() {
            let rule = &self.scene().logic.rules[i];
            if self.logic.eligible(rule)
                && executed
                && (single
                    || self
                        .breakpoints
                        .contains(&(self.current.clone(), rule.id.clone())))
            {
                self.suspended = Some(frame);
                return false;
            }
            frame.rules.pop_front();
            if self.logic.eligible(rule) {
                let mut output = Default::default();
                let mut trace = Vec::new();
                let previous = self.logic.clone();
                if let Err(e) = self
                    .run_rule(i, &mut output, &mut trace)
                    .and_then(|_| self.commit_rules(output, trace))
                {
                    self.logic = previous;
                    self.errors.push(e);
                    break;
                }
                executed = true;
            }
        }
        self.stop_at_next_rule = single;
        self.finish_frame(frame.dt, frame.simulate, std::time::Instant::now())
    }

    fn finish_frame(&mut self, dt: f32, simulate: bool, author: std::time::Instant) -> bool {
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
                Effect::Preload(id) => {
                    if let Err(e) = self.preload(&id) {
                        self.errors.push(e);
                    }
                }
                Effect::Unload(id) => {
                    if let Some(rx) = self.loads.remove(&id) {
                        let _ = std::thread::Builder::new()
                            .name("forge-scene-unload".into())
                            .spawn(move || drop(rx));
                    }
                }
                Effect::Travel(id, loading) => {
                    next.get_or_insert((id, Some(loading)));
                }
                Effect::Scene(id) => {
                    next.get_or_insert((id, None));
                }
                Effect::Save(id) => {
                    if self.game.scenes.contains_key(&id) || self.packed.contains_key(&id) {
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
                        if let Some(id) = self.progress.checkpoint.as_ref().filter(|id| {
                            self.game.scenes.contains_key(*id) || self.packed.contains_key(*id)
                        }) {
                            next = Some((id.clone(), None));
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
        let Some((id, loading)) = next else {
            return false;
        };
        if let Some(loading) = loading {
            let scene = self.read_scene(&loading);
            if self.activate(loading, scene) {
                match self.preload(&id) {
                    Ok(()) => self.destination = Some(id),
                    Err(e) => self.errors.push(e),
                }
                return true;
            }
            return false;
        }
        let scene = self.read_scene(&id);
        self.activate(id, scene)
    }

    fn read_scene(&self, id: &str) -> Result<Scene, String> {
        if let Some((bytes, _)) = self.packed.get(id) {
            return Scene::decode(bytes);
        }
        self.game
            .scenes
            .get(id)
            .cloned()
            .ok_or_else(|| format!("Unknown scene '{id}'."))
    }

    pub fn preload(&mut self, id: &str) -> Result<(), String> {
        if self.loads.contains_key(id) {
            return Ok(());
        }
        let bytes = self
            .packed
            .get(id)
            .ok_or_else(|| format!("'{id}' is not a streaming destination."))?
            .0
            .clone();
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("forge-scene-load".into())
            .spawn(move || {
                let _ = tx.send(Scene::decode(&bytes));
            })
            .map_err(|e| e.to_string())?;
        self.loads.insert(id.into(), rx);
        Ok(())
    }

    fn activate(&mut self, next: String, scene: Result<Scene, String>) -> bool {
        match scene.and_then(Playback::new) {
            Ok(play) => {
                self.errors.extend(self.play.take_script_errors());
                self.messages.clear();
                let previous = std::mem::replace(&mut self.play, play);
                if self.packed.contains_key(&self.current) {
                    let scene = previous.into_scene();
                    let _ = std::thread::Builder::new()
                        .name("forge-scene-unload".into())
                        .spawn(move || drop(scene));
                }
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
