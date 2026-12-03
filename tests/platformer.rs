use forge3d::{
    canvas2d::{empty_2d, Body},
    controls::{Action, InputControls},
    export,
    game::{Game, GamePlayback},
    runtime::{Object, Shape},
    workspace::Project,
};
use macroquad::prelude::Vec2;

const STEP: f32 = 1. / 60.;

fn position(run: &GamePlayback) -> [f32; 3] {
    run.scene().objects[0].position
}

fn complete(game: Game) {
    let mut run = GamePlayback::new(game).unwrap();
    assert_eq!(run.current(), "menu");
    run.ui_action("start").unwrap();
    assert!(run.tick(Vec2::ZERO, STEP));
    assert_eq!(run.current(), "yard");
    for _ in 0..30 {
        run.tick(Vec2::ZERO, STEP);
    }
    assert!((position(&run)[1] - 9.54).abs() < 0.001);

    let mut fell = false;
    for _ in 0..220 {
        run.tick(Vec2::X, STEP);
        let [x, y, _] = position(&run);
        fell |= y > 10.;
        if fell && x == 3. {
            break;
        }
    }
    assert!(fell);
    assert_eq!(run.current(), "yard");
    assert_eq!(position(&run)[0], 3.);

    for (level, next, takeoff) in [
        ("yard", "bridge", [11.3, 23.3]),
        ("bridge", "finish", [16.3, 25.3]),
    ] {
        let mut jumps = 0;
        for _ in 0..450 {
            let mut input = InputControls::default();
            if jumps < takeoff.len() && position(&run)[0] >= takeoff[jumps] {
                input.actions.insert(Action::Jump);
                jumps += 1;
            }
            if run.tick_input(Vec2::X, &input, STEP) {
                break;
            }
        }
        assert_eq!(jumps, 2, "{level} stopped at {:?}", position(&run));
        assert_eq!(
            run.current(),
            next,
            "{level} stopped at {:?}",
            position(&run)
        );
    }
    run.ui_action("start").unwrap();
    assert!(run.tick(Vec2::ZERO, STEP));
    assert_eq!(run.current(), "yard");
    assert!(run.take_script_errors().is_empty());
}

#[test]
fn afterlight_round_trips_project_and_export_and_completes_both_levels() {
    let temp = tempfile::tempdir().unwrap();
    let project_file = temp.path().join("Afterlight.forge-project.json");
    Project::platformer()
        .unwrap()
        .save(&project_file, false)
        .unwrap();
    let game = Project::load(&project_file).unwrap().game(None).unwrap();
    complete(game.clone());
    let output = temp.path().join("game");
    export::collection(&game, &output).unwrap();
    let start = std::fs::read(output.join("assets/scene.json")).unwrap();
    let additional = std::fs::read(output.join("assets/scenes.json")).unwrap();
    complete(Game::decode(&start, Some(&additional)).unwrap());
}

#[test]
fn tile_resize_preserves_painted_intersection_and_body_has_to_be_root() {
    let mut scene = empty_2d();
    let canvas = scene.canvas2d.as_mut().unwrap();
    canvas.paint(0, 1, 2, 1);
    canvas.paint(0, 20, 2, 1);
    canvas.add_layer("Decoration", false);
    canvas.paint(1, 0, 0, 1);
    canvas.resize(3, 5);
    assert!(canvas.solid(1, 2));
    assert!(!canvas.solid(0, 0));
    canvas.paint(0, 1, 2, 0);
    assert!(!canvas.solid(1, 2));
    canvas.resize(30, 6);
    assert!(!canvas.solid(20, 2));

    let parent = scene
        .add_object(Object::new("Parent", Shape::Empty))
        .unwrap();
    let mut object = Object::new("Body", Shape::Empty);
    object.body2d = Some(Body::default());
    let child = scene.add_object(object).unwrap();
    assert!(scene.set_parent(child, Some(parent)).is_err());
    scene.validate().unwrap();
}

#[test]
fn sprite_animation_wraps_within_the_atlas_range() {
    let scene = Project::platformer().unwrap().scene("yard").unwrap();
    let sprite = scene.objects[0].sprite2d.as_ref().unwrap();
    assert_eq!(sprite.frame_at(0.), 2);
    assert_eq!(sprite.frame_at(0.34), 5);
    assert_eq!(sprite.frame_at(0.45), 2);
}

#[test]
fn scene_capture_keeps_tiles_below_the_courier() {
    let scene = Project::platformer().unwrap().scene("yard").unwrap();
    let data = forge3d::capture::png(&scene, 320, 180).unwrap();
    let frame = image::load_from_memory(&data).unwrap().into_rgba8();
    // Camera center (10, 8), 15 pixels per tile.
    assert_eq!(frame.get_pixel(100, 121).0, [106, 233, 182, 255]);
    assert_eq!(frame.get_pixel(100, 33).0, [27, 43, 72, 255]);
    assert_eq!(frame.get_pixel(57, 107).0, [41, 255, 225, 255]);
}

#[test]
fn stamps_clip_to_edges_and_autotiles_follow_neighbour_edits() {
    use forge3d::canvas2d::{Brush, Canvas};
    let mut canvas = Canvas::new(4, 4);
    let stamp = Brush {
        width: 2,
        tiles: vec![0, 1, 1, 1],
    };
    canvas.stamp(0, 0, 0, &stamp, false);
    canvas.layers[0].autotile = Some(9);
    assert_eq!(canvas.tile_frame(&canvas.layers[0], 1, 1), 9 + 1 + 8);
    canvas.paint(0, 0, 1, 0);
    assert_eq!(canvas.tile_frame(&canvas.layers[0], 1, 1), 10);
    canvas.stamp(0, -1, -1, &stamp, false);
    assert!(canvas.solid(0, 0));
    canvas.stamp(0, -1, -1, &stamp, true);
    assert!(!canvas.solid(0, 0));
}

#[test]
fn bridge_keeps_integer_camera_scale_and_pinned_platform_swings() {
    let game = Project::platformer().unwrap().game(Some("bridge")).unwrap();
    let scene = &game.scenes["bridge"];
    let canvas = scene.canvas2d.as_ref().unwrap();
    for (w, h) in [(320., 180.), (1280., 720.), (1001., 801.)] {
        let r = canvas.view_area([10.013, 8.017, 0.].into(), 10.5, w / h, h);
        let scale = h / r.h / 16.;
        assert!((scale - scale.round()).abs() < 1e-5 && scale >= 1.);
    }
    let platform = scene
        .objects
        .iter()
        .find(|o| o.name == "Suspended platform")
        .unwrap();
    let id = platform.id;
    let initial = Vec2::new(platform.position[0], platform.position[1]);
    let anchor = Vec2::from_array(platform.body2d.as_ref().unwrap().hinge.unwrap());
    let mut play = GamePlayback::new(game).unwrap();
    for _ in 0..30 {
        play.tick(Vec2::ZERO, STEP);
    }
    let platform = play.scene().objects.iter().find(|o| o.id == id).unwrap();
    let pos = Vec2::new(platform.position[0], platform.position[1]);
    assert!(pos.distance(initial) > 0.2 && platform.rotation[2].abs() > 1.);
    assert!((pos.distance(anchor) - initial.distance(anchor)).abs() < 0.03);
}

#[test]
fn polygon_queries_respect_shape_and_tile_boundaries() {
    use forge3d::canvas2d::{objects_at, raycast};
    let mut scene = empty_2d();
    let mut o = Object::new("Ramp", Shape::Empty);
    o.position = [5., 5., 0.];
    o.body2d = Some(Body {
        polygon: vec![[-1., 1.], [1., -1.], [1., 1.]],
        ..Default::default()
    });
    let id = scene.add_object(o).unwrap();
    assert!(objects_at(&scene, [4.2, 4.2]).is_empty());
    assert_eq!(objects_at(&scene, [5.8, 5.8]), [id]);
    let hit = raycast(&scene, [5., 2.], [0., 2.], 10., None).unwrap();
    assert_eq!(hit.object, Some(id));
    assert!((hit.distance - 3.).abs() < 1e-4);
    scene.canvas2d.as_mut().unwrap().paint(0, 2, 2, 1);
    assert_eq!(
        raycast(&scene, [3., 2.5], [-1., 0.], 1., None)
            .unwrap()
            .tile,
        Some([2, 2])
    );
    scene.objects[0].body2d.as_mut().unwrap().polygon =
        vec![[0., 0.], [1., 1.], [0., 1.], [1., 0.]];
    assert!(scene.validate().is_err());
}

#[test]
fn released_afterlight_scenario_reaches_finish() {
    let play = GamePlayback::new(Project::platformer().unwrap().game(None).unwrap()).unwrap();
    forge3d::logic_test::run(
        play,
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/afterlight.logic.json"),
    )
    .unwrap();
}

#[test]
fn restitution_changes_dynamic_floor_impact_and_shadows_occlude_light() {
    use forge3d::canvas2d::{BodyKind, Light};
    let mut scene = empty_2d();
    scene.camera.target = [5., 5., 0.];
    scene.camera.distance = 10.;
    let canvas = scene.canvas2d.as_mut().unwrap();
    for x in 0..10 {
        canvas.paint(0, x, 8, 1);
    }
    let mut body = Object::new("Bouncer", Shape::Empty);
    body.position = [5., 5., 0.];
    body.body2d = Some(Body {
        kind: BodyKind::Dynamic,
        ..Default::default()
    });
    scene.add_object(body).unwrap();
    let rebound = |mut s: forge3d::runtime::Scene, bounce| {
        s.objects[0].body2d.as_mut().unwrap().material.restitution = bounce;
        let mut play = GamePlayback::new(Game::single(s)).unwrap();
        let mut landed = false;
        let mut top = 8_f32;
        for _ in 0..120 {
            play.tick(Vec2::ZERO, STEP);
            let y = play.scene().objects[0].position[1];
            landed |= y > 7.45;
            if landed {
                top = top.min(y);
            }
        }
        assert!(landed);
        top
    };
    assert!(rebound(scene.clone(), 1.) < rebound(scene.clone(), 0.) - 0.25);
    let canvas = scene.canvas2d.as_mut().unwrap();
    canvas.lights.push(Light {
        position: [3., 5.],
        radius: 5.,
        color: [255, 200, 80, 240],
        shadows: true,
    });
    let sample = |s: &forge3d::runtime::Scene| {
        image::load_from_memory(&forge3d::capture::png(s, 200, 200).unwrap())
            .unwrap()
            .into_rgba8()
            .get_pixel(125, 100)[0]
    };
    let shadow = sample(&scene);
    scene.canvas2d.as_mut().unwrap().lights[0].shadows = false;
    assert!(sample(&scene) > shadow + 12);
}
