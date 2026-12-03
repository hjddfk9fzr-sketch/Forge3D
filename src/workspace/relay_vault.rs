use super::*;
use crate::{
    canvas2d::{self, Body, BodyKind, Sprite},
    controls::Action as InputAction,
    visual_logic::{Action, Condition, Event, Rule, Value},
};

fn set(variable: &str, value: Value) -> Action {
    Action::Set {
        variable: variable.into(),
        value,
    }
}
fn equals(variable: &str, equals: Value) -> Condition {
    Condition {
        variable: variable.into(),
        equals,
    }
}
fn rule(id: &str, event: Event, conditions: Vec<Condition>, actions: Vec<Action>) -> Rule {
    Rule {
        id: id.into(),
        event,
        conditions,
        actions,
    }
}
fn cue(cue: &str) -> Action {
    Action::Sound { cue: cue.into() }
}
fn contact(object: u64, player: u64, enter: bool) -> Event {
    Event::Contact {
        object,
        other: Some(player),
        enter,
        sensor: true,
    }
}
fn button_event(button: &str) -> Event {
    Event::Ui {
        button: button.into(),
    }
}

impl Project {
    pub fn relay_vault() -> Result<Self, String> {
        let source = Self::platformer()?.scene("yard")?;
        let mut scene = canvas2d::empty_2d();
        scene.title = "Relay Vault".into();
        scene.application.title = scene.title.clone();
        scene.application.identifier = "org.forge3d.relayvault".into();
        scene.application.version = env!("CARGO_PKG_VERSION").into();
        scene.application.version_code = 190;
        scene.camera.target = [11., 6.7, 0.];
        scene.camera.distance = 13.5;
        let canvas = scene.canvas2d.as_mut().unwrap();
        canvas.resize(23, 14);
        canvas.background = [13, 25, 43, 255];
        canvas.atlases = source.canvas2d.unwrap().atlases;
        canvas.layers[0].atlas = Some("afterlight".into());
        canvas.add_layer("Bulkhead", false);
        canvas.layers[1].atlas = Some("afterlight".into());
        canvas.layers[1].depth = -2;
        for x in 0..23 {
            for y in 10..14 {
                canvas.paint(0, x, y, if y == 10 { 1 } else { 8 });
            }
            for y in 6 - (x / 3) % 2..10 {
                canvas.paint(1, x, y, 2);
            }
        }

        let sprite = |first, frames, size| Sprite {
            atlas: "afterlight".into(),
            first,
            frames,
            fps: if frames > 1 { 6. } else { 0. },
            depth: 2,
            size,
        };
        let mut player = Object::new("Courier", Shape::Empty);
        player.position = [2.5, 9.4, 0.];
        player.speed = 5.;
        player.body2d = Some(Body {
            kind: BodyKind::Character,
            size: [0.65, 0.92],
            jump_speed: 9.,
            ..Body::default()
        });
        player.sprite2d = Some(sprite(2, 4, [1.3, 1.35]));
        let player = scene.add_object(player)?;

        let mut cell = Object::new("Power cell", Shape::Empty);
        cell.position = [7.5, 9.3, 0.];
        cell.body2d = Some(Body {
            kind: BodyKind::Sensor,
            size: [0.9, 1.4],
            ..Body::default()
        });
        cell.sprite2d = Some(sprite(6, 1, [0.72, 0.88]));
        let cell = scene.add_object(cell)?;

        let mut door = Object::new("Vault gate", Shape::Empty);
        door.position = [16.5, 8., 0.];
        door.body2d = Some(Body {
            size: [0.7, 4.],
            ..Body::default()
        });
        door.sprite2d = Some(sprite(6, 1, [1.2, 4.]));
        let door = scene.add_object(door)?;

        let mut panel = Object::new("Gate control area", Shape::Empty);
        panel.position = [14.7, 9., 0.];
        panel.body2d = Some(Body {
            kind: BodyKind::Sensor,
            size: [2., 2.],
            ..Body::default()
        });
        let panel = scene.add_object(panel)?;

        let mut exit = Object::new("Vault exit", Shape::Empty);
        exit.position = [20.5, 9., 0.];
        exit.body2d = Some(Body {
            kind: BodyKind::Sensor,
            size: [1.6, 2.],
            ..Body::default()
        });
        exit.sprite2d = Some(sprite(6, 1, [1.2, 2.]));
        let exit = scene.add_object(exit)?;

        scene.presentation.reference_aspect = Some(16. / 9.);
        scene.presentation.widgets = vec![
            text([0.03, 0.03, 0.32, 0.08], "RELAY VAULT"),
            text([0.03, 0.13, 0.44, 0.055], "Power cells {{cells}} / 1"),
            text([0.20, 0.23, 0.60, 0.072], "{{status}}"),
            button([0.71, 0.04, 0.12, 0.068], "interact", "Open [E]", UiKey::E),
            button([0.84, 0.04, 0.13, 0.068], "save", "Save [S]", UiKey::S),
            button([0.71, 0.12, 0.12, 0.068], "pause", "Pause [P]", UiKey::P),
            button([0.84, 0.12, 0.13, 0.068], "resume", "Resume [R]", UiKey::R),
        ];
        scene.presentation.sounds = BTreeMap::from([
            ("pickup".into(), demo_tone(720., 0.14)?.into()),
            ("gate".into(), demo_tone(350., 0.22)?.into()),
        ]);
        scene.presentation.sound_groups =
            BTreeMap::from([("effects".into(), 0.72), ("interface".into(), 0.5)]);
        scene.presentation.sound_routes = BTreeMap::from([
            ("gate".into(), "effects".into()),
            ("pickup".into(), "interface".into()),
        ]);

        let yes = Value::Bool(true);
        let no = Value::Bool(false);
        let status = |text: &str| set("status", Value::Text(text.into()));
        let hide_cell = Action::Visible {
            object: cell,
            visible: false,
        };
        let open_door = vec![
            Action::Position {
                object: door,
                xyz: [16.5, -5., 0.],
            },
            Action::Visible {
                object: door,
                visible: false,
            },
        ];
        let open = |id, event| {
            let mut actions = open_door.clone();
            actions.extend([
                set("door-open", yes.clone()),
                status("Gate open. Reach the vault exit."),
                cue("gate"),
                Action::Save,
            ]);
            rule(
                id,
                event,
                vec![
                    equals("at-panel", yes.clone()),
                    equals("cells", Value::Integer(1)),
                    equals("door-open", no.clone()),
                    equals("paused", no.clone()),
                ],
                actions,
            )
        };
        scene.logic.variables = BTreeMap::from([
            ("cells".into(), Value::Integer(0)),
            ("door-open".into(), no.clone()),
            ("at-panel".into(), no.clone()),
            ("paused".into(), no.clone()),
            ("complete".into(), no.clone()),
            ("status".into(), Value::Text("Find the power cell.".into())),
        ]);
        scene.logic.rules = vec![
            rule(
                "reset-transient",
                Event::Start,
                vec![],
                vec![set("at-panel", no.clone()), set("paused", no.clone())],
            ),
            rule(
                "restore-cell",
                Event::Start,
                vec![equals("cells", Value::Integer(1))],
                vec![hide_cell.clone()],
            ),
            rule(
                "restore-door",
                Event::Start,
                vec![equals("door-open", yes.clone())],
                open_door.clone(),
            ),
            rule(
                "hint",
                Event::Timer { seconds: 3. },
                vec![equals("cells", Value::Integer(0))],
                vec![status("Move right to collect the power cell.")],
            ),
            rule(
                "take-cell",
                contact(cell, player, true),
                vec![equals("cells", Value::Integer(0))],
                vec![
                    Action::Add {
                        variable: "cells".into(),
                        amount: 1,
                    },
                    hide_cell,
                    cue("pickup"),
                    status("Approach the gate and press E."),
                ],
            ),
            rule(
                "panel-enter",
                contact(panel, player, true),
                vec![],
                vec![set("at-panel", yes.clone())],
            ),
            rule(
                "panel-exit",
                contact(panel, player, false),
                vec![],
                vec![set("at-panel", no.clone())],
            ),
            open(
                "unlock-input",
                Event::Input {
                    action: InputAction::Interact,
                },
            ),
            open("unlock-button", button_event("interact")),
            rule(
                "pause",
                button_event("pause"),
                vec![equals("paused", no.clone())],
                vec![set("paused", yes.clone()), Action::Pause { paused: true }],
            ),
            rule(
                "resume",
                button_event("resume"),
                vec![equals("paused", yes.clone())],
                vec![set("paused", no.clone()), Action::Pause { paused: false }],
            ),
            rule("save", button_event("save"), vec![], vec![Action::Save]),
            rule(
                "complete",
                contact(exit, player, true),
                vec![equals("door-open", yes.clone()), equals("complete", no)],
                vec![
                    set("complete", yes),
                    status("Vault cleared. Progress saved."),
                    cue("pickup"),
                    Action::Save,
                ],
            ),
        ];
        Self::new("vault", &scene)
    }
}

fn demo_tone(frequency: f32, seconds: f32) -> Result<Vec<u8>, String> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 22_050,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::new(&mut bytes, spec).map_err(|e| e.to_string())?;
    for i in 0..(seconds * 22_050.) as usize {
        let t = i as f32 / 22_050.;
        let envelope = (t * 100.).min(1.) * (1. - t / seconds);
        let sample = (std::f32::consts::TAU * frequency * t).sin() * envelope;
        writer
            .write_sample((sample * 8000.) as i16)
            .map_err(|e| e.to_string())?;
    }
    writer.finalize().map_err(|e| e.to_string())?;
    Ok(bytes.into_inner())
}
