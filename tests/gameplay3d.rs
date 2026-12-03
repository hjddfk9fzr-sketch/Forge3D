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

#[test]
fn lift_hall_replans_and_both_agents_change_floors() {
    let game = Project::signal_foundry().unwrap().game(None).unwrap();
    forge3d::logic_test::run(
        GamePlayback::new(game).unwrap(),
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/foundry.logic.json"),
    )
    .unwrap();
}

#[test]
fn continuous_body_and_shape_sweeps_stop_at_thin_wall() {
    use forge3d::{
        physics::SweepShape,
        runtime::{Object, Shape},
    };
    let mut scene = Scene::empty();
    scene.gravity = [0.; 3];
    let mut wall = Object::new("Stop", Shape::Cube);
    wall.scale = [0.05, 3., 3.];
    let wall_id = scene
        .add_object({
            wall.body = Some(Body::default());
            wall
        })
        .unwrap();
    let mut cart = Object::new("Fast bearing", Shape::Sphere);
    cart.position = [-3., 0., 0.];
    cart.body = Some(Body {
        kind: BodyKind::Dynamic,
        collider: ColliderKind::Sphere,
        size: [0.2; 3],
        initial_velocity: [600., 0., 0.],
        ..Default::default()
    });
    let id = scene.add_object(cart).unwrap();
    let mut play = Playback::new(scene).unwrap();
    for shape in [SweepShape::Sphere(0.25), SweepShape::Box([0.5; 3])] {
        let hit = play
            .sweep(shape, [-2., 0., 0.], [5., 0., 0.], Some(id))
            .unwrap()
            .unwrap();
        assert_eq!(hit.object_id, wall_id);
        assert!((hit.distance - 1.725).abs() < 0.005);
        assert!(hit.normal[0] < -0.99);
    }
    for _ in 0..15 {
        play.tick(Vec2::ZERO, 1. / 60.);
    }
    assert!(play.scene().objects[1].position[0] < 0.);
}

#[test]
fn slider_stops_at_world_limit_and_terrain_survives_project_save() {
    use forge3d::{
        level_tools,
        physics::{Joint, JointKind},
        runtime::{Object, Shape},
    };
    let mut scene = Scene::empty();
    let mut lift = Object::new("Slider", Shape::Cube);
    lift.position = [2., 4., 0.];
    lift.body = Some(Body {
        kind: BodyKind::Dynamic,
        joint: Some(Joint {
            kind: JointKind::Slider,
            anchor: lift.position,
            axis: [0., 1., 0.],
            limits: [-1., 1.],
        }),
        ..Default::default()
    });
    scene.add_object(lift).unwrap();
    let mut play = Playback::new(scene.clone()).unwrap();
    for _ in 0..180 {
        play.tick(Vec2::ZERO, 1. / 60.);
    }
    let [x, y, z] = play.scene().objects[0].position;
    assert!(
        (x - 2.).abs() < 0.001 && z.abs() < 0.001 && (y - 3.).abs() < 0.02,
        "{x} {y} {z}"
    );
    let grid = level_tools::terrain(&mut scene, [0.; 3], 8, 1.).unwrap();
    level_tools::sculpt(&mut scene, grid, [0.; 3], 2., 1.5).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("Terrain.forge-project.json");
    Project::new("terrain", &scene)
        .unwrap()
        .save(&path, false)
        .unwrap();
    let scene = Project::load(&path).unwrap().scene("terrain").unwrap();
    let hit = forge3d::physics::surface_ray(&scene, [0., 5., 0.], [0., -1., 0.], None)
        .unwrap()
        .unwrap();
    assert_eq!(hit.object_id, grid);
    assert!((hit.point[1] - 1.5).abs() < 0.001);
}

#[test]
fn gate_changes_upper_deck_route_and_joint_respects_anchor() {
    let game = Project::signal_foundry()
        .unwrap()
        .game(Some("annex"))
        .unwrap();
    let run = |close: bool| {
        let mut play = GamePlayback::new(game.clone()).unwrap();
        let mut crossing = None;
        let mut swings = false;
        for i in 0..800 {
            if close && i == 54 {
                play.ui_action("close").unwrap();
            }
            play.tick(Vec2::ZERO, 1. / 60.);
            let robot = play
                .scene()
                .objects
                .iter()
                .find(|o| o.name == "Lift technician")
                .unwrap();
            let [x, y, z] = robot.position;
            if y > 3. && x.abs() < 0.3 {
                crossing = Some(z);
            }
            let arm = play
                .scene()
                .objects
                .iter()
                .find(|o| o.name == "Inspection pendulum")
                .unwrap();
            let offset = macroquad::prelude::Vec3::from_array(arm.position)
                - macroquad::prelude::vec3(4.6, 2.6, 2.);
            assert!((offset.length() - 0.4f32.hypot(0.6)).abs() < 0.04);
            swings |= arm.rotation[2].abs() > 1.;
        }
        assert!(swings);
        crossing.unwrap()
    };
    assert!((run(false) - 0.25).abs() < 0.8);
    assert!((run(true) - 0.25).abs() > 1.3);
}

#[test]
fn opposing_technicians_pass_without_overlapping_on_the_same_deck() {
    let mut scene = Project::signal_foundry().unwrap().scene("annex").unwrap();
    let mut agents = scene.objects.iter_mut().filter(|o| o.nav_agent.is_some());
    let a = agents.next().unwrap();
    a.position = [-3.75, 0.55, 0.25];
    a.nav_agent.as_mut().unwrap().goal = [3.75, 0., 0.25];
    let b = agents.next().unwrap();
    b.position = [3.75, 0.55, 0.25];
    b.nav_agent.as_mut().unwrap().goal = [-3.75, 0., 0.25];
    let mut play = Playback::new(scene).unwrap();
    let mut nearest = 10_f32;
    let mut finished = false;
    for _ in 0..400 {
        play.tick(Vec2::ZERO, 1. / 60.);
        let mut agents = play
            .scene()
            .objects
            .iter()
            .filter(|o| o.nav_agent.is_some());
        let a = agents.next().unwrap().position;
        let b = agents.next().unwrap().position;
        nearest = nearest.min((a[0] - b[0]).hypot(a[2] - b[2]));
        finished |= a[0] > 3.5 && b[0] < -3.5;
    }
    assert!(
        finished && nearest >= 0.59,
        "finished={finished}, separation={nearest}"
    );
}
