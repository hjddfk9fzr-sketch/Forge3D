use forge3d::{
    export,
    game::{Game, GamePlayback},
    physics::{Body, BodyKind, ColliderKind, EventKind},
    runtime::{Playback, Scene},
    workspace::Project,
};
use macroquad::prelude::Vec2;

fn complete(game: Game) {
    let mut play = GamePlayback::new(game).unwrap();
    let id = |name| {
        play.scene()
            .objects
            .iter()
            .find(|o| o.name == name)
            .unwrap()
            .id
    };
    let (robot, operator, robot_dock, operator_dock) = (
        id("Service robot"),
        id("Operator"),
        id("Robot dock sensor"),
        id("Operator dock sensor"),
    );
    let mesh = play.scene().navigation.as_ref().unwrap();
    let robot_start = play.scene().objects[play.scene().object_index(robot).unwrap()].position;
    let path = mesh.route(robot_start, [7.25, 0.6, 0.25]).unwrap();
    assert!(path
        .iter()
        .any(|point| point[0].abs() < 1.5 && point[2].abs() > 2.4));
    assert!(path
        .iter()
        .any(|point| point[0] > 5. && (point[1] - 0.6).abs() < 0.01));
    let hit = play
        .raycast([6., 4., -4.], [0., -1., 0.], 6., None)
        .unwrap()
        .unwrap();
    assert!((hit.point[1] - 0.6).abs() < 0.01);
    let furnace = id("Furnace compound");
    let hit = play
        .raycast([-3., 0.9, 0.], [1., 0., 0.], 4., None)
        .unwrap()
        .unwrap();
    assert_eq!(hit.object_id, furnace);
    let mut robot_triggered = false;
    let mut operator_triggered = false;
    let mut traveled = false;
    let mut detoured = false;
    let mut stepped = false;
    for i in 0..740 {
        let movement = if i < 255 { Vec2::X } else { Vec2::ZERO };
        play.tick(movement, 1. / 60.);
        stepped |= play.profile().steps > 0;
        let robot_object = &play.scene().objects[play.scene().object_index(robot).unwrap()];
        traveled |= robot_object
            .animation
            .as_ref()
            .is_some_and(|p| p.clip == "Sweep");
        let [x, _, z] = robot_object.position;
        detoured |= x.abs() < 1.5 && z.abs() > 2.4;
        for event in play.take_events().0 {
            if event.kind == EventKind::TriggerEnter {
                robot_triggered |=
                    [event.a, event.b].contains(&robot) && [event.a, event.b].contains(&robot_dock);
                operator_triggered |= [event.a, event.b].contains(&operator)
                    && [event.a, event.b].contains(&operator_dock);
            }
        }
    }
    let robot_object = &play.scene().objects[play.scene().object_index(robot).unwrap()];
    let operator_object = &play.scene().objects[play.scene().object_index(operator).unwrap()];
    assert!(stepped && traveled && detoured);
    assert!(
        robot_triggered,
        "robot stopped at {:?}",
        robot_object.position
    );
    assert!(
        operator_triggered,
        "operator stopped at {:?}",
        operator_object.position
    );
    assert_eq!(robot_object.animation.as_ref().unwrap().clip, "Reach");
    assert!(play.scene().objects[play.scene().object_index(robot_dock).unwrap()].visible);
    assert!(play.take_script_errors().is_empty());
}

#[test]
fn foundry_runs_path_transitions_and_both_docks_from_project_and_export() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("foundry.forge-project.json");
    Project::signal_foundry()
        .unwrap()
        .save(&file, false)
        .unwrap();
    let game = Project::load(&file).unwrap().game(None).unwrap();
    complete(game.clone());
    let built = temp.path().join("export");
    export::collection(&game, &built).unwrap();
    let start = std::fs::read(built.join("assets/scene.json")).unwrap();
    let additional = std::fs::read(built.join("assets/scenes.json")).unwrap();
    complete(Game::decode(&start, Some(&additional)).unwrap());
}

#[test]
fn character_respects_both_collision_masks() {
    let mut scene = Scene::physics_demo();
    scene.objects[1].body = Some(Body {
        layer: 2,
        mask: u32::MAX,
        ..Body::character()
    });
    scene.objects[3].body.as_mut().unwrap().layer = 4;
    let exercise = |scene| {
        let mut playback = Playback::new(scene).unwrap();
        for _ in 0..160 {
            playback.tick(Vec2::X, 1. / 60.);
        }
        playback.scene().objects[1].position[0]
    };
    assert!(exercise(scene.clone()) < 1.7);
    scene.objects[3].body.as_mut().unwrap().mask &= !(1 << 2);
    assert!(exercise(scene.clone()) > 3.);
    scene.objects[3].body.as_mut().unwrap().mask = u32::MAX;
    scene.objects[1].body.as_mut().unwrap().mask &= !(1 << 4);
    assert!(exercise(scene) > 3.);
}

#[test]
fn mesh_rejects_moving_bodies_and_missing_models() {
    let mut scene = Project::signal_foundry().unwrap().scene("foundry").unwrap();
    scene.objects[0].body.as_mut().unwrap().kind = BodyKind::Dynamic;
    assert!(scene.validate().unwrap_err().contains("static body"));
    let mut scene = Scene::physics_demo();
    scene.objects[0].body.as_mut().unwrap().collider = ColliderKind::Mesh;
    assert!(scene
        .validate()
        .unwrap_err()
        .contains("static imported model"));
}
