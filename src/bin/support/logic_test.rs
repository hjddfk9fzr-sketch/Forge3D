use forge3d::{
    controls::{InputControls, Key},
    game::{Game, GamePlayback},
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
    },
    Press {
        key: Key,
    },
    Button {
        id: String,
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
            Self::Tick { frames, movement } => {
                let input = InputControls::default();
                for _ in 0..frames.get() {
                    tick(play, movement.into(), &input)?;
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

pub fn run(game: Game, path: &Path) -> Result<(), String> {
    let source = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let steps: Vec<Step> =
        serde_json::from_slice(&source).map_err(|e| format!("{}: {e}", path.display()))?;
    let count = steps.len();
    if count == 0 {
        return Err("Scenario has no steps.".into());
    }
    let mut play = GamePlayback::new(game)?;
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
