use forge3d::{
    modifier::{Behavior, Modifier},
    runtime::{Object, Playback, Scene, Shape},
};
use macroquad::prelude::Vec2;
#[test]
fn stack_order_local_axes_and_disabled_entries_survive_save() {
    let mut scene = Scene::empty();
    let mut object = Object::new("Rotor", Shape::Cube);
    object.rotation[2] = 90.;
    for behavior in [
        Behavior::Move {
            units_per_second: [1., 0., 0.],
            local: true,
        },
        Behavior::LimitPosition {
            min: [-1.; 3],
            max: [0.02; 3],
        },
    ] {
        object.modifiers.push(Modifier {
            enabled: true,
            behavior,
        });
    }
    object.modifiers.push(Modifier {
        enabled: false,
        behavior: Behavior::Move {
            units_per_second: [3.; 3],
            local: false,
        },
    });
    scene.add_object(object).unwrap();
    let mut scene = Scene::decode(&serde_json::to_vec(&scene).unwrap()).unwrap();
    let run = |scene: Scene| {
        let mut p = Playback::new(scene).unwrap();
        p.tick(Vec2::ZERO, 0.1);
        p.scene().objects[0].position
    };
    let pos = run(scene.clone());
    assert!(pos[0].abs() < 1e-5 && (pos[1] - 0.02).abs() < 1e-5 && pos[2] == 0.);
    scene.objects[0].modifiers.swap(0, 1);
    assert!((run(scene.clone())[1] - 0.1).abs() < 1e-5);
    scene.objects[0].modifiers[0].behavior = Behavior::LimitPosition {
        min: [1.; 3],
        max: [0.; 3],
    };
    assert!(scene.validate().is_err());
}
