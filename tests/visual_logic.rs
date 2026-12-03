use forge3d::{
    controls::{InputControls, Key},
    export,
    game::{Game, GamePlayback},
    gameplay::{Command, Systems},
    progress::Progress,
    runtime::{Object, Scene, Shape},
    visual_logic::{Action, Event, Rule, Value},
    workspace::Project,
};
use macroquad::prelude::{Rect, Vec2};

const STEP: f32 = 1. / 60.;

fn run(game: Game, save_path: &std::path::Path) {
    let mut play = GamePlayback::new(game.clone()).unwrap();
    play.tick(Vec2::ZERO, STEP);
    for _ in 0..150 {
        play.tick(Vec2::X, STEP);
        play.take_events();
    }
    assert_eq!(play.variables()["cells"], Value::Integer(1));
    assert_eq!(play.variables()["at-panel"], Value::Bool(true));
    play.ui_action("pause").unwrap();
    play.tick(Vec2::ZERO, STEP);
    let x = play.scene().objects[0].position[0];
    assert!(play.logic_paused());
    for _ in 0..30 {
        play.tick(-Vec2::X, STEP);
    }
    assert_eq!(play.scene().objects[0].position[0], x);
    play.ui_action("resume").unwrap();
    play.tick(Vec2::ZERO, STEP);
    assert!(!play.logic_paused());
    let mut controls = InputControls::default();
    controls.pressed.insert(Key::E);
    play.tick_input(Vec2::ZERO, &controls, STEP);
    assert_eq!(play.variables()["door-open"], Value::Bool(true));
    assert!(play.logic_trace().contains(&"unlock-input".to_string()));
    assert!(play.take_progress_changed());
    assert_eq!(play.take_sounds(), ["gate"]);
    for _ in 0..72 {
        play.tick(Vec2::X, STEP);
        play.take_events();
    }
    assert_eq!(play.variables()["complete"], Value::Bool(true));
    assert!(play.take_progress_changed());
    play.progress().save(save_path).unwrap();
    assert!(play.take_script_errors().is_empty());

    let mut restored =
        GamePlayback::with_progress(game, Progress::load(save_path).unwrap()).unwrap();
    restored.tick(Vec2::ZERO, STEP);
    assert_eq!(restored.variables()["complete"], Value::Bool(true));
    assert!(
        !restored
            .scene()
            .objects
            .iter()
            .find(|o| o.name == "Power cell")
            .unwrap()
            .visible
    );
    let door = restored
        .scene()
        .objects
        .iter()
        .find(|o| o.name == "Vault gate")
        .unwrap();
    assert!(!door.visible && door.position[1] < 0.);
}

#[test]
fn relay_vault_passes_after_project_load_and_export_then_restores_saved_state() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("Vault.forge-project.json");
    Project::relay_vault().unwrap().save(&path, false).unwrap();
    let game = Project::load(&path).unwrap().game(None).unwrap();
    run(game.clone(), &temp.path().join("progress.json"));
    let output = temp.path().join("export");
    export::collection(&game, &output).unwrap();
    let start = std::fs::read(output.join("assets/scene.json")).unwrap();
    let additional = std::fs::read(output.join("assets/scenes.json")).unwrap();
    run(
        Game::decode(&start, Some(&additional)).unwrap(),
        &temp.path().join("export-save.json"),
    );
}

fn rust_visible(
    _: &Scene,
    object: &Object,
    input: &Value,
    out: &mut Vec<Command>,
) -> Result<(), String> {
    let Value::Bool(visible) = input else {
        return Err("expected boolean".into());
    };
    out.push(Command::SetVisible {
        id: object.id,
        visible: *visible,
    });
    Ok(())
}

#[test]
fn native_action_reuses_gameplay_commands_and_checks_registration() {
    let mut scene = Scene::empty();
    let id = scene
        .add_object(Object::new("Lamp", Shape::Sphere))
        .unwrap();
    scene.logic.rules.push(Rule {
        id: "lamp".into(),
        event: Event::Start,
        conditions: vec![],
        actions: vec![Action::Rust {
            object: id,
            name: "custom.lamp".into(),
            value: Value::Bool(false),
        }],
    });
    let game = Game::single(scene);
    assert!(GamePlayback::new(game.clone())
        .err()
        .unwrap()
        .contains("Unregistered visual action"));
    let mut systems = Systems::default();
    systems
        .register_action("custom.lamp", rust_visible)
        .unwrap();
    let mut play = GamePlayback::with_systems(game, Progress::default(), systems).unwrap();
    play.tick(Vec2::ZERO, STEP);
    assert!(!play.scene().objects[0].visible);
}

#[test]
fn migrates_legacy_progress_and_fits_hud_at_design_aspect() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("progress.json");
    std::fs::write(&file, r#"{"version":1,"checkpoint":"amber","volume":0.5}"#).unwrap();
    let progress = Progress::load(&file).unwrap();
    assert_eq!(progress.checkpoint.as_deref(), Some("amber"));
    assert!(progress.variables.is_empty());
    progress.save(&file).unwrap();
    let json: serde_json::Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    assert_eq!(json["version"], 2);

    let scene = Project::relay_vault().unwrap().scene("vault").unwrap();
    let fitted = scene.presentation.viewport(Rect::new(0., 0., 800., 800.));
    assert_eq!(fitted, Rect::new(0., 175., 800., 450.));
    assert!((scene.presentation.cue_volume("pickup", 0.8) - 0.4).abs() < 1e-6);
    assert_eq!(
        forge3d::presentation::expand_variables("Cell {{cells}}", &scene.logic.variables),
        "Cell 0"
    );
}

#[test]
fn export_reports_unresolved_graph_references() {
    let mut scene = Project::relay_vault().unwrap().scene("vault").unwrap();
    scene.logic.rules[0].actions = vec![Action::Scene {
        id: "missing-room".into(),
    }];
    assert!(export::validate(&Game::single(scene))
        .unwrap_err()
        .contains("missing-room"));
}

#[test]
fn one_shot_timer_and_animation_marker_fire_from_the_same_graph() {
    let mut scene = Scene::rendering_demo();
    let arm = &mut scene.objects[1];
    let clip = arm.animation.as_ref().unwrap().clip.clone();
    arm.animation_markers.insert(
        clip,
        vec![forge3d::animation::Marker {
            name: "peak".into(),
            time: 0.25,
        }],
    );
    scene
        .logic
        .variables
        .insert("pulses".into(), Value::Integer(0));
    for (id, event, amount) in [
        ("timer", Event::Timer { seconds: 0.1 }, 1),
        (
            "marker",
            Event::Animation {
                object: arm.id,
                marker: "peak".into(),
            },
            10,
        ),
    ] {
        scene.logic.rules.push(Rule {
            id: id.into(),
            event,
            conditions: vec![],
            actions: vec![Action::Add {
                variable: "pulses".into(),
                amount,
            }],
        });
    }
    let mut play = GamePlayback::new(Game::single(scene)).unwrap();
    for _ in 0..60 {
        play.tick(Vec2::ZERO, STEP);
    }
    assert_eq!(play.variables()["pulses"], Value::Integer(11));
    assert_eq!(play.logic_trace(), ["marker"]);
}

#[test]
fn batch_logic_test_runs_relay_vault_and_identifies_failed_step() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("Vault.forge-project.json");
    Project::relay_vault().unwrap().save(&path, false).unwrap();
    let run = |scenario: &std::path::Path| {
        std::process::Command::new(env!("CARGO_BIN_EXE_forge3d-batch"))
            .arg("logic-test")
            .arg(&path)
            .arg(scenario)
            .output()
            .unwrap()
    };
    let example =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/relay-vault.logic.json");
    let result = run(&example);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );

    let failure = temp.path().join("failure.json");
    std::fs::write(
        &failure,
        r#"[{"op":"tick","frames":1},{"op":"expect_scene","id":"missing"}]"#,
    )
    .unwrap();
    let result = run(&failure);
    assert_eq!(result.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&result.stderr)
        .contains("step 2 in scene 'vault': expected scene 'missing'"));
}

#[test]
fn debugger_steps_eligible_rules_once_and_keeps_scene_time_frozen() {
    let mut scene = Scene::empty();
    scene.logic.variables.insert("n".into(), Value::Integer(0));
    for id in ["first", "second", "third"] {
        scene.logic.rules.push(Rule {
            id: id.into(),
            event: Event::Start,
            conditions: vec![],
            actions: vec![Action::Add {
                variable: "n".into(),
                amount: 1,
            }],
        });
    }
    let mut play = GamePlayback::new(Game::single(scene)).unwrap();
    play.breakpoint("main", "second", true);
    play.tick(Vec2::ZERO, STEP);
    assert_eq!(play.stopped_rule(), Some("second"));
    assert_eq!(play.variables()["n"], Value::Integer(1));
    play.tick(Vec2::ZERO, STEP);
    assert_eq!(play.variables()["n"], Value::Integer(1));
    play.request_resume(true);
    play.tick(Vec2::ZERO, STEP);
    assert_eq!(play.stopped_rule(), Some("third"));
    assert_eq!(play.variables()["n"], Value::Integer(2));
    play.request_resume(false);
    play.tick(Vec2::ZERO, STEP);
    assert_eq!(play.stopped_rule(), None);
    play.tick(Vec2::ZERO, STEP);
    assert_eq!(play.variables()["n"], Value::Integer(3));
}

#[test]
fn transit_round_trip_recreates_scene_objects_and_keeps_session_state() {
    let project = Project::transit().unwrap();
    let mut play = GamePlayback::new(project.game(None).unwrap()).unwrap();
    forge3d::logic_test::run(
        GamePlayback::new(project.game(None).unwrap()).unwrap(),
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/transit.logic.json"),
    )
    .unwrap();
    play.breakpoint("station", "departure", true);
    play.ui_action("depart").unwrap();
    play.tick(Vec2::ZERO, STEP);
    assert_eq!(play.stopped_rule(), Some("departure"));
    play.request_resume(false);
    assert!(play.tick(Vec2::ZERO, STEP));
    assert_eq!(play.current(), "loading");
    assert_eq!(play.variables()["trips"], Value::Integer(1));
    assert!(play.take_script_errors().is_empty());
}

#[test]
fn unloading_a_prefetch_allows_retry_and_subgraphs_cannot_recurse() {
    let mut game = Project::transit().unwrap().game(None).unwrap();
    let station = game.scenes.get_mut("station").unwrap();
    let actions = &mut station.logic.rules[0].actions;
    actions.extend([
        Action::Preload {
            id: "station".into(),
        },
        Action::Unload {
            id: "observatory".into(),
        },
        Action::Preload {
            id: "observatory".into(),
        },
    ]);
    let play = GamePlayback::new(game.clone()).unwrap();
    forge3d::logic_test::run(
        play,
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/transit.logic.json"),
    )
    .unwrap();
    let station = game.scenes.get_mut("station").unwrap();
    let subgraph = station
        .logic
        .rules
        .iter_mut()
        .find(|r| r.event == Event::Subgraph)
        .unwrap();
    subgraph.actions.push(Action::Call {
        id: subgraph.id.clone(),
    });
    assert!(GamePlayback::new(game)
        .err()
        .unwrap()
        .contains("count-trip"));
}
