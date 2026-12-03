use forge3d::{
    controls::{Action, InputControls},
    game::GamePlayback,
    workspace::Project,
};
use macroquad::prelude::Vec2;

#[test]
fn ridge_skip_and_play_converge() {
    let project = Project::ridge_signal().unwrap();
    let mut normal = GamePlayback::new(project.game(None).unwrap()).unwrap();
    let mut skip = GamePlayback::new(project.game(None).unwrap()).unwrap();
    for p in [&mut normal, &mut skip] {
        for _ in 0..182 {
            p.tick(Vec2::ZERO, 1. / 60.);
        }
        let actor = &p.scene().objects[1];
        assert!((actor.position[0] - 0.5).abs() < 0.001);
        assert!(actor.position[1] > 0.09);
    }
    let mut input = InputControls::default();
    input.actions.insert(Action::Interact);
    skip.tick_input(Vec2::ZERO, &input, 1. / 60.);
    let mut cues = Vec::new();
    for _ in 0..180 {
        normal.tick(Vec2::ZERO, 1. / 60.);
        cues.extend(normal.take_sounds());
    }
    assert_eq!(normal.scene().camera, skip.scene().camera);
    assert_eq!(
        normal.scene().objects[2].position,
        skip.scene().objects[2].position
    );
    assert_eq!(skip.scene().objects[2].position[1], 1.1);
    assert_eq!(normal.variables(), skip.variables());
    assert_eq!(
        skip.variables()["acquired"],
        forge3d::visual_logic::Value::Bool(true)
    );
    assert!(cues == ["signal"]);
    assert!(skip.take_sounds().is_empty());
    for play in [&mut normal, &mut skip] {
        let start = play.scene().objects[3].position[0];
        play.tick(Vec2::X, 1. / 60.);
        assert!(play.scene().objects[3].position[0] > start);
    }
}
