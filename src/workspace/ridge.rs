use super::*;
use crate::{
    animation::{Clip, Interpolation, Player, Property, Track},
    cinematic::{Channel, Cue, Curve, Ease, Key, Timeline},
    motion::{Ik, Layer, Mixer},
    visual_logic::{Action, Event, Rule, Value},
};

impl Project {
    pub fn ridge_signal() -> Result<Self, String> {
        let mut scene = Scene::rendering_demo();
        scene.title = "Ridge Signal".into();
        scene.application.title = scene.title.clone();
        scene.application.identifier = "org.forge3d.ridgesignal".into();
        scene.application.version = env!("CARGO_PKG_VERSION").into();
        scene.application.version_code = 245;
        scene.objects[0].rotation[2] = 10.;
        let actor = &mut scene.objects[1];
        actor.name = "Ridge surveyor".into();
        actor.position = [-2.5, -0.43, 0.];
        actor.animation = Some(Player {
            clip: "Ascent".into(),
            looping: false,
            ..Player::default()
        });
        actor.mixer = Some(Mixer {
            parameter: 0.65,
            layers: vec![Layer {
                weight: 0.8,
                mask: vec![1],
                samples: vec![(0., "Sweep".into()), (1., "Reach".into())],
            }],
            root: Some(0),
            ik: vec![Ik {
                tip: 1,
                chain: 1,
                target: [0.18, 1.4, 0.15],
                weight: 0.5,
            }],
        });
        let id = actor.id;
        let rig = std::sync::Arc::make_mut(scene.models[0].rig.as_mut().unwrap());
        rig.clips.push(Clip {
            name: "Ascent".into(),
            duration: 3.,
            markers: vec![],
            tracks: vec![Track {
                node: 0,
                property: Property::Translation,
                interpolation: Interpolation::Linear,
                times: vec![0., 3.],
                values: vec![[0.; 4], [3., 0.529, 0., 0.]],
            }],
        });
        let curve = |object, channel, values: [f32; 3]| Curve {
            object,
            channel,
            keys: [0, 45, 90]
                .into_iter()
                .zip(values)
                .map(|(frame, value)| Key {
                    frame,
                    value,
                    ease: Ease::Smooth,
                })
                .collect(),
        };
        let beacon = scene.objects[2].id;
        scene.timeline = Some(Timeline {
            delay: 3.,
            curves: vec![
                curve(None, Channel::Yaw, [scene.camera.yaw, -28., 33.]),
                curve(None, Channel::Distance, [8., 4., 8.]),
                curve(None, Channel::X, [0., 1.35, 0.]),
                curve(Some(beacon), Channel::Y, [0.65, 1.8, 1.1]),
                curve(Some(id), Channel::Blend, [0.65, 1., 0.3]),
            ],
            cues: vec![
                (45, Cue::Sound("signal".into())),
                (
                    90,
                    Cue::Event {
                        object: id,
                        name: "acquired".into(),
                    },
                ),
            ],
            ..Default::default()
        });
        scene
            .presentation
            .sounds
            .insert("signal".into(), demo_cue()?.into());
        scene
            .logic
            .variables
            .insert("acquired".into(), Value::Bool(false));
        scene.logic.rules.push(Rule {
            id: "receive".into(),
            event: Event::Animation {
                object: id,
                marker: "acquired".into(),
            },
            conditions: vec![],
            actions: vec![Action::Set {
                variable: "acquired".into(),
                value: Value::Bool(true),
            }],
        });
        scene
            .presentation
            .widgets
            .push(crate::presentation::Widget {
                rect: [0.02, 0.02, 0.68, 0.07],
                kind: crate::presentation::WidgetKind::Text {
                    text: "Ridge Signal   |   Interact to skip the camera sequence".into(),
                },
            });
        let mut vane = Object::new("Beacon rotor", Shape::Cube);
        vane.parent = Some(beacon);
        vane.position = [0., 0.6, 0.];
        vane.scale = [1.6, 0.12, 0.24];
        vane.modifiers.push(crate::modifier::Modifier {
            enabled: true,
            behavior: crate::modifier::Behavior::Rotate {
                degrees_per_second: [0., 60., 0.],
            },
        });
        scene.add_object(vane)?;
        Self::new("ridge", &scene)
    }
}
