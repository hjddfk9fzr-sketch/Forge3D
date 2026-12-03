use crate::{
    controls::{Action, InputControls, Key},
    game::GamePlayback,
    visual_logic::Value,
};
use macroquad::prelude::Vec2;
use serde::Deserialize;
use std::{fs, num::NonZeroU32, path::Path};

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Step {
    Tick {
        frames: NonZeroU32,
        #[serde(default)]
        movement: [f32; 2],
        #[serde(default)]
        action: Option<Action>,
    },
    Press {
        key: Key,
    },
    Button {
        id: String,
    },
    WaitScene {
        id: String,
    },
    ExpectRotation {
        object: u64,
        degrees: [f32; 3],
        tolerance: f32,
    },
    ExpectScene {
        id: String,
    },
    ExpectVariable {
        name: String,
        value: Value,
    },
}

fn tick(play: &mut GamePlayback, movement: Vec2, controls: &InputControls) -> Result<(), String> {
    play.tick_input(movement, controls, 1.0 / 60.0);
    play.take_events();
    play.take_sounds();
    let errors = play.take_script_errors();
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

impl Step {
    fn execute(self, play: &mut GamePlayback) -> Result<(), String> {
        match self {
            Self::Tick {
                frames,
                movement,
                action,
            } => {
                let mut input = InputControls::default();
                input.actions.extend(action);
                for _ in 0..frames.get() {
                    tick(play, movement.into(), &input)?;
                    input.actions.clear();
                }
            }
            Self::Press { key } => {
                let mut input = InputControls::default();
                input.keys.insert(key);
                input.pressed.insert(key);
                tick(play, Vec2::ZERO, &input)?;
                input.keys.clear();
                input.pressed.clear();
                input.released.insert(key);
                tick(play, Vec2::ZERO, &input)?;
            }
            Self::Button { id } => {
                play.ui_action(&id)?;
                tick(play, Vec2::ZERO, &InputControls::default())?;
            }
            Self::WaitScene { id } => {
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
                while play.current() != id {
                    if std::time::Instant::now() >= deadline {
                        return Err(format!("timed out waiting for scene '{id}'"));
                    }
                    tick(play, Vec2::ZERO, &InputControls::default())?;
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
            }
            Self::ExpectRotation {
                object,
                degrees,
                tolerance,
            } => {
                let scene = play.scene();
                let actual = scene.objects[scene.object_index(object)?].rotation;
                if !tolerance.is_finite()
                    || tolerance < 0.
                    || !actual
                        .into_iter()
                        .zip(degrees)
                        .all(|(a, b)| ((a - b + 180.).rem_euclid(360.) - 180.).abs() <= tolerance)
                {
                    return Err(format!(
                        "object {object} rotation {actual:?}, expected {degrees:?} ±{tolerance}"
                    ));
                }
            }
            Self::ExpectScene { id } if play.current() != id => {
                return Err(format!("expected scene '{id}', got '{}'", play.current()));
            }
            Self::ExpectVariable { name, value } => match play.variables().get(&name) {
                Some(actual) if actual == &value => {}
                Some(actual) => {
                    return Err(format!("'{name}': expected {value:?}, got {actual:?}"))
                }
                None => return Err(format!("unknown variable '{name}'")),
            },
            Self::ExpectScene { .. } => {}
        }
        Ok(())
    }
}

pub fn run(mut play: GamePlayback, path: &Path) -> Result<(), String> {
    let source = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let steps: Vec<Step> =
        serde_json::from_slice(&source).map_err(|e| format!("{}: {e}", path.display()))?;
    let count = steps.len();
    if count == 0 {
        return Err("Scenario has no steps.".into());
    }
    for (i, step) in steps.into_iter().enumerate() {
        step.execute(&mut play).map_err(|e| {
            format!(
                "{}: step {} in scene '{}': {e}",
                path.display(),
                i + 1,
                play.current()
            )
        })?;
    }
    println!("Passed {count} steps in {}.", path.display());
    Ok(())
}
