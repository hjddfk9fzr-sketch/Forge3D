use super::*;
use crate::{
    animation_graph::{Condition, Graph, State, Transition},
    lighting::{Skybox, Surface},
    navigation::{Agent, Bake, Mesh},
    physics::{Body, ColliderKind, ColliderPart},
    runtime::{ModelVertex, Part, View},
};

fn floor_model() -> Model {
    let mut vertices = Vec::new();
    for (x, y, slope) in [
        (-9., 0., 0.),
        (3., 0., 0.15),
        (5., 0.6, 0.15),
        (9., 0.6, 0.),
    ] {
        for z in [-5., 5.] {
            let normal = macroquad::prelude::vec3(-slope, 1., 0.).normalize();
            vertices.push(ModelVertex {
                position: [x, y, z],
                normal: normal.to_array(),
                uv: [(x + 9.) / 18., (z + 5.) / 10.],
                color: [0.32 + (x + 9.) * 0.005, 0.45, 0.53, 1.],
            });
        }
    }
    Model {
        name: "Foundry ramp".into(),
        parts: vec![Part {
            surface: Surface {
                roughness: 0.84,
                ..Surface::default()
            },
            metallic_roughness: None,
            normal_map: None,
            emissive_texture: None,
            node: None,
            skin: None,
            influences: Vec::new(),
            vertices,
            indices: vec![0, 1, 2, 2, 1, 3, 2, 3, 4, 4, 3, 5, 4, 5, 6, 6, 5, 7],
            texture: None,
        }]
        .into(),
        lods: Default::default(),
        rig: None,
    }
}

fn block(name: &str, position: [f32; 3], size: [f32; 3], color: [f32; 4]) -> Object {
    let mut object = Object::new(name, Shape::Cube);
    object.position = position;
    object.scale = size;
    object.surface = Some(Surface {
        base_color: color,
        roughness: 0.66,
        ..Surface::default()
    });
    object
}

impl Project {
    pub fn signal_foundry() -> Result<Self, String> {
        let mut scene = Scene::empty();
        scene.title = "Signal Foundry".into();
        scene.application.title = scene.title.clone();
        scene.application.identifier = "org.forge3d.signalfoundry".into();
        scene.application.version = env!("CARGO_PKG_VERSION").into();
        scene.application.version_code = 180;
        scene.camera = View {
            target: [0., 0., 0.],
            yaw: 0.,
            pitch: 47.,
            distance: 22.,
        };
        scene.lighting.skybox = Skybox::Sunset;
        scene.lighting.environment_strength = 0.25;
        scene.lighting.shadow_extent = 16.;
        scene.models.push(floor_model());
        let mut floor = Object::new("Foundry floor and ramp", Shape::Model(0));
        floor.body = Some(Body {
            collider: ColliderKind::Mesh,
            ..Body::default()
        });
        scene.add_object(floor)?;

        let parts = [
            ColliderPart {
                offset: [-0.85, 1.55, 0.35],
                size: [1.6, 3.1, 3.7],
                ..ColliderPart::default()
            },
            ColliderPart {
                offset: [0.85, 1.55, -0.35],
                size: [1.8, 3.1, 3.7],
                ..ColliderPart::default()
            },
        ];
        let mut obstruction = Object::new("Furnace compound", Shape::Empty);
        obstruction.body = Some(Body {
            collider: ColliderKind::Compound,
            parts: parts.to_vec(),
            ..Body::default()
        });
        let furnace = scene.add_object(obstruction)?;
        for (i, part) in parts.into_iter().enumerate() {
            let mut casing = block(
                "Furnace housing",
                part.offset,
                part.size,
                [0.66, 0.26 + i as f32 * 0.09, 0.12, 1.],
            );
            casing.parent = Some(furnace);
            scene.add_object(casing)?;
            for z in [-1.25, 0., 1.25] {
                let mut vent = block(
                    "Copper heat fin",
                    [part.offset[0], 3.19, part.offset[2] + z],
                    [1.42, 0.17, 0.18],
                    [0.94, 0.57, 0.24, 1.],
                );
                vent.parent = Some(furnace);
                scene.add_object(vent)?;
            }
        }
        for z in [-4.65, 4.65] {
            for x in [-8., -6., -4., -2., 0., 2., 4., 6., 8.] {
                let y = ((x - 3_f32) * 0.3).clamp(0., 0.6);
                scene.add_object(block(
                    "Boundary light",
                    [x, y + 0.045, z],
                    [1.55, 0.09, 0.08],
                    [0.18, 0.76, 0.76, 1.],
                ))?;
            }
        }
        let mut robot_model = Scene::rendering_demo().models.remove(0);
        robot_model.name = "Foundry service robot".into();
        for part in std::sync::Arc::make_mut(&mut robot_model.parts) {
            for vertex in &mut part.vertices {
                vertex.position[1] -= 0.68;
            }
        }
        scene.models.push(robot_model);
        let mut npc = Object::new("Service robot", Shape::Model(1));
        npc.position = [-7., 0.62, 0.25];
        npc.scale = [0.7; 3];
        npc.body = Some(Body {
            layer: 1,
            mask: (1 << 0) | (1 << 3),
            size: [0.90, 1.55, 0.90],
            ..Body::character()
        });
        npc.speed = 2.2;
        npc.nav_agent = Some(Agent {
            goal: [7.25, 0.6, 0.25],
        });
        npc.animation_graph = Some(Graph {
            initial: 0,
            states: [("Idle", "Reach"), ("Travel", "Sweep")]
                .into_iter()
                .map(|(name, clip)| State {
                    name: name.into(),
                    clip: clip.into(),
                    looping: true,
                })
                .collect(),
            transitions: vec![
                Transition {
                    from: 0,
                    to: 1,
                    when: Condition::Moving,
                    blend: 0.20,
                },
                Transition {
                    from: 1,
                    to: 0,
                    when: Condition::Idle,
                    blend: 0.30,
                },
            ],
        });
        scene.add_object(npc)?;

        let mut player = Object::new("Operator", Shape::Sphere);
        player.position = [-6.75, 0.58, -3.2];
        player.scale = [0.83; 3];
        player.speed = 3.3;
        player.body = Some(Body {
            layer: 2,
            mask: (1 << 0) | (1 << 3),
            size: [0.9, 1.3, 0.9],
            ..Body::character()
        });
        player.surface = Some(Surface {
            base_color: [0.12, 0.77, 0.9, 1.],
            metallic: 0.42,
            ..Surface::default()
        });
        player.script = Some(
            r#"fn update(object, dt, input) {
            if object.y < -4.0 { object.x = -6.75; object.y = 0.58; object.z = -3.2; }
            object
        }"#
            .into(),
        );
        scene.add_object(player)?;

        for z in [-3.3, 0.25] {
            let pad_name = if z < 0. {
                "Operator dock"
            } else {
                "Robot dock"
            };
            let who = if z < 0. { "Operator" } else { "Service robot" };
            scene.add_object(block(
                pad_name,
                [7.25, 0.64, z],
                [1.6, 0.08, 1.5],
                if z < 0. {
                    [0.09, 0.77, 0.86, 1.]
                } else {
                    [0.78, 0.47, 0.13, 1.]
                },
            ))?;
            let mut trigger = Object::new(format!("{pad_name} sensor"), Shape::Sphere);
            trigger.position = [7.25, 1.14, z];
            trigger.visible = false;
            trigger.surface = Some(Surface {
                base_color: [0.32, 1., 0.36, 1.],
                ..Surface::default()
            });
            trigger.body = Some(Body {
                sensor: true,
                layer: 3,
                mask: (1 << 1) | (1 << 2),
                size: [1.45, 1.45, 1.45],
                ..Body::default()
            });
            trigger.script = Some(format!(
                r#"fn update(object, dt, input) {{ object }}
                   fn on_event(object, event) {{
                       if event.kind == "trigger_enter" && event.other_name == "{who}" {{ object.visible = true; }}
                       object
                   }}"#
            ));
            scene.add_object(trigger)?;
        }
        scene.presentation.widgets = vec![
            text([0.04, 0.035, 0.4, 0.055], "SIGNAL FOUNDRY"),
            text(
                [0.04, 0.10, 0.64, 0.045],
                "Reach the cyan dock. The service robot takes the amber dock.",
            ),
        ];
        scene.navigation = Some(Mesh::bake(
            &scene,
            Bake {
                min: [-8.75, -0.6, -4.75],
                max: [8.75, 2.5, 4.75],
                radius: 0.32,
                height: 1.1,
                mask: 1,
                step: 0.25,
                ..Bake::default()
            },
        )?);
        Self::new("foundry", &scene)
    }
}
