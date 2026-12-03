use super::{number, vector, Color32, RichText};
use egui_macroquad::egui::{self, Ui};
use forge3d::{
    animation::MAX_BLEND_SECONDS,
    animation_graph::{Condition, Graph, State, Transition},
    navigation::{Agent, Bake, Mesh},
    physics::{Body, ColliderKind, ColliderPart},
    runtime::{Model, Object, Scene},
};
use std::{collections::VecDeque, time::Duration};

fn mask(ui: &mut Ui, value: &mut u32) {
    egui::CollapsingHeader::new(format!("Mask · {:08X}", *value))
        .id_salt("mask")
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui.small_button("All").clicked() {
                    *value = u32::MAX;
                }
                if ui.small_button("None").clicked() {
                    *value = 0;
                }
            });
            egui::Grid::new("mask-flags").num_columns(4).show(ui, |ui| {
                for bit in 0..32 {
                    let bitmask = 1_u32 << bit;
                    let mut on = *value & bitmask != 0;
                    if ui.checkbox(&mut on, bit.to_string()).changed() {
                        *value ^= bitmask;
                    }
                    if bit % 4 == 3 {
                        ui.end_row();
                    }
                }
            });
        });
}

pub(super) fn groups(ui: &mut Ui, body: &mut Body) {
    ui.add(
        egui::DragValue::new(&mut body.layer)
            .range(0..=31)
            .prefix("Layer "),
    );
    mask(ui, &mut body.mask);
    if body.collider == ColliderKind::Box {
        ui.checkbox(&mut body.nav_blocker, "Live navigation blocker (root box)");
    } else {
        body.nav_blocker = false;
    }
    if body.kind == forge3d::physics::BodyKind::Dynamic {
        use forge3d::physics::{Joint, JointKind};
        ui.checkbox(&mut body.ccd, "Continuous collision detection");
        vector(ui, "Initial velocity", &mut body.initial_velocity, 0.1);
        let mut enabled = body.joint.is_some();
        if ui.checkbox(&mut enabled, "World joint").changed() {
            body.joint = enabled.then_some(Joint {
                kind: JointKind::Hinge,
                anchor: [0.; 3],
                axis: [0., 0., 1.],
                limits: [-45., 45.],
            });
        }
        if let Some(j) = &mut body.joint {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut j.kind, JointKind::Hinge, "Hinge");
                ui.selectable_value(&mut j.kind, JointKind::Slider, "Slider");
            });
            vector(ui, "World anchor", &mut j.anchor, 0.1);
            vector(ui, "Axis", &mut j.axis, 0.1);
            ui.label(if j.kind == JointKind::Hinge {
                "Limits (degrees)"
            } else {
                "Limits (units)"
            });
            for v in &mut j.limits {
                ui.add(egui::DragValue::new(v).speed(0.1));
            }
        }
    } else {
        body.joint = None;
    }
}

pub(super) fn compound(ui: &mut Ui, body: &mut Body) {
    if body.parts.is_empty() {
        body.parts.push(ColliderPart::default());
    }
    let can_remove = body.parts.len() > 1;
    let mut remove = None;
    for (index, part) in body.parts.iter_mut().enumerate() {
        ui.push_id(index, |ui| {
            ui.collapsing(format!("Part {}", index + 1), |ui| {
                egui::ComboBox::from_id_salt("primitive")
                    .selected_text(format!("{:?}", part.collider))
                    .show_ui(ui, |ui| {
                        for kind in [
                            ColliderKind::Box,
                            ColliderKind::Sphere,
                            ColliderKind::Capsule,
                        ] {
                            ui.selectable_value(&mut part.collider, kind, format!("{kind:?}"));
                        }
                    });
                vector(ui, "Offset", &mut part.offset, 0.025);
                vector(ui, "Rotation", &mut part.rotation, 0.5);
                for (axis, size) in ["X ", "Y ", "Z "].into_iter().zip(&mut part.size) {
                    number(ui, axis, size, 0.001..=10_000.);
                }
                if ui
                    .add_enabled(can_remove, egui::Button::new("Remove part"))
                    .clicked()
                {
                    remove = Some(index);
                }
            });
        });
    }
    if let Some(index) = remove {
        body.parts.remove(index);
    }
    if ui
        .add_enabled(body.parts.len() < 32, egui::Button::new("Add part"))
        .clicked()
    {
        body.parts.push(ColliderPart::default());
    }
}

pub(super) fn nav_mesh(
    ui: &mut Ui,
    scene: &mut Scene,
    settings: &mut Bake,
    visible: &mut bool,
    status: &mut String,
) {
    egui::CollapsingHeader::new("Navigation mesh").show(ui, |ui| {
        vector(ui, "Bounds min", &mut settings.min, 0.1);
        vector(ui, "Bounds max", &mut settings.max, 0.1);
        number(ui, "Cell size", &mut settings.cell, 0.1..=10.);
        number(ui, "Agent radius", &mut settings.radius, 0.05..=10.);
        number(ui, "Agent height", &mut settings.height, 0.1..=20.);
        number(ui, "Max step", &mut settings.step, 0.01..=5.);
        number(ui, "Max slope", &mut settings.slope_degrees, 0. ..=65.);
        ui.push_id("bake", |ui| mask(ui, &mut settings.mask));
        ui.checkbox(visible, "Show mesh in scene");
        if ui.button("Bake navigation mesh").clicked() {
            match Mesh::bake(scene, *settings) {
                Ok(mut mesh) => {
                    if let Some(old) = &scene.navigation {
                        mesh.links.clone_from(&old.links);
                    }

                    *status = format!(
                        "Navigation mesh baked with {} walkable cells.",
                        mesh.walkable_cells()
                    );
                    scene.navigation = Some(mesh);
                    *visible = true;
                }
                Err(error) => *status = error,
            }
        }
        if let Some(mesh) = &mut scene.navigation {
            let mut remove = None;
            for (i, pair) in mesh.links.iter_mut().enumerate() {
                ui.push_id(i, |ui| {
                    vector(ui, "Pad A", &mut pair[0], 0.1);
                    vector(ui, "Pad B", &mut pair[1], 0.1);
                    if ui.small_button("Remove transfer").clicked() {
                        remove = Some(i);
                    }
                });
            }
            if let Some(i) = remove {
                mesh.links.remove(i);
            }
            if mesh.links.len() < 128 && ui.button("Add two-way transfer").clicked() {
                mesh.links.push([[0.; 3], [0., 3., 0.]]);
            }

            ui.label(format!("{} walkable cells", mesh.walkable_cells()));
            if ui.small_button("Remove navigation mesh").clicked() {
                scene.navigation = None;
            }
        }
    });
}

pub(super) fn agent(ui: &mut Ui, object: &mut Object) {
    if !object.is_character() {
        object.nav_agent = None;
        return;
    }
    ui.collapsing("Navigation agent", |ui| {
        let mut enabled = object.nav_agent.is_some();
        if ui.checkbox(&mut enabled, "Follow a goal").changed() {
            object.nav_agent = enabled.then_some(Agent {
                goal: object.position,
            });
            if enabled && object.speed <= 0. {
                object.speed = 3.;
            }
        }
        if let Some(agent) = &mut object.nav_agent {
            vector(ui, "Destination XYZ", &mut agent.goal, 0.05);
            number(ui, "Run speed", &mut object.speed, 0.01..=50.);
        }
    });
}

pub(super) fn animation_graph(ui: &mut Ui, object: &mut Object, model: Option<&Model>) {
    let Some(rig) = model
        .and_then(|model| model.rig.as_ref())
        .filter(|rig| !rig.clips.is_empty())
    else {
        return;
    };
    egui::CollapsingHeader::new("Animation graph").show(ui, |ui| {
        let mut enabled = object.animation_graph.is_some();
        if ui
            .checkbox(&mut enabled, "Drive animation from states")
            .changed()
        {
            object.animation_graph = enabled.then(|| Graph {
                initial: 0,
                states: vec![State {
                    name: "Idle".into(),
                    clip: rig.clips[0].name.clone(),
                    looping: true,
                }],
                transitions: Vec::new(),
            });
        }
        let Some(graph) = &mut object.animation_graph else {
            return;
        };
        let can_remove = graph.states.len() > 1;
        let mut remove = None;
        for (index, state) in graph.states.iter_mut().enumerate() {
            ui.push_id(("state", index), |ui| {
                ui.collapsing(format!("{} · {}", index + 1, state.name), |ui| {
                    ui.text_edit_singleline(&mut state.name);
                    egui::ComboBox::from_id_salt("state-clip")
                        .selected_text(&state.clip)
                        .show_ui(ui, |ui| {
                            for clip in &rig.clips {
                                ui.selectable_value(&mut state.clip, clip.name.clone(), &clip.name);
                            }
                        });
                    ui.checkbox(&mut state.looping, "Loop");
                    ui.radio_value(&mut graph.initial, index, "Initial state");
                    if ui
                        .add_enabled(can_remove, egui::Button::new("Remove state"))
                        .clicked()
                    {
                        remove = Some(index);
                    }
                });
            });
        }
        if let Some(index) = remove {
            graph.states.remove(index);
            graph
                .transitions
                .retain(|t| t.from != index && t.to != index);
            for t in &mut graph.transitions {
                t.from -= usize::from(t.from > index);
                t.to -= usize::from(t.to > index);
            }
            graph.initial = if graph.initial == index {
                0
            } else {
                graph.initial - usize::from(graph.initial > index)
            };
        }
        if ui
            .add_enabled(graph.states.len() < 64, egui::Button::new("Add state"))
            .clicked()
        {
            graph.states.push(State {
                name: format!("State {}", graph.states.len() + 1),
                clip: rig.clips[0].name.clone(),
                looping: true,
            });
        }
        ui.separator();
        let mut remove = None;
        let mut earlier = None;
        for (index, t) in graph.transitions.iter_mut().enumerate() {
            ui.push_id(("transition", index), |ui| {
                ui.collapsing(
                    format!(
                        "{} → {} · {:?}",
                        graph.states[t.from].name, graph.states[t.to].name, t.when
                    ),
                    |ui| {
                        let (from, to) = (t.from, t.to);
                        for (title, value, excluded) in
                            [("From", &mut t.from, to), ("To", &mut t.to, from)]
                        {
                            egui::ComboBox::from_label(title)
                                .selected_text(&graph.states[*value].name)
                                .show_ui(ui, |ui| {
                                    for (i, state) in graph
                                        .states
                                        .iter()
                                        .enumerate()
                                        .filter(|(i, _)| *i != excluded)
                                    {
                                        ui.selectable_value(value, i, &state.name);
                                    }
                                });
                        }
                        egui::ComboBox::from_label("Condition")
                            .selected_text(format!("{:?}", t.when))
                            .show_ui(ui, |ui| {
                                for c in [
                                    Condition::Moving,
                                    Condition::Idle,
                                    Condition::Grounded,
                                    Condition::Airborne,
                                    Condition::Always,
                                ] {
                                    ui.selectable_value(&mut t.when, c, format!("{c:?}"));
                                }
                            });
                        number(ui, "Blend (seconds)", &mut t.blend, 0. ..=MAX_BLEND_SECONDS);
                        if ui
                            .add_enabled(index > 0, egui::Button::new("Move earlier"))
                            .clicked()
                        {
                            earlier = Some(index);
                        }
                        if ui.button("Remove transition").clicked() {
                            remove = Some(index);
                        }
                    },
                );
            });
        }
        if let Some(index) = remove {
            graph.transitions.remove(index);
        } else if let Some(index) = earlier {
            graph.transitions.swap(index - 1, index);
        }
        if ui
            .add_enabled(
                graph.states.len() > 1 && graph.transitions.len() < 256,
                egui::Button::new("Add transition"),
            )
            .clicked()
        {
            graph.transitions.push(Transition {
                from: 0,
                to: 1,
                when: Condition::Moving,
                blend: 0.2,
            });
        }
    });
}

#[derive(Default)]
pub(super) struct Profile(VecDeque<[f64; 3]>);

impl Profile {
    pub fn sample(&mut self, timing: forge3d::performance::Timing, render: Duration) {
        if self.0.len() == 120 {
            self.0.pop_front();
        }
        self.0.push_back(
            [render, timing.physics, timing.logic].map(|time| time.as_secs_f64() * 1000.),
        );
    }

    pub fn show(&mut self, ui: &mut Ui, external: bool) {
        if external {
            ui.label(
                "Rust Play runs in a separate process. This panel measures the editor process.",
            );
        }
        ui.horizontal(|ui| {
            ui.label("CPU milliseconds per frame");
            if ui.small_button("Clear").clicked() {
                self.0.clear();
            }
        });
        let Some(latest) = self.0.back() else { return };
        let means = std::array::from_fn::<_, 3, _>(|i| {
            self.0.iter().map(|sample| sample[i]).sum::<f64>() / self.0.len() as f64
        });
        let max = means.iter().copied().fold(0.25_f64, f64::max);
        for (index, (label, color)) in [
            ("Render submission", Color32::from_rgb(87, 164, 222)),
            ("Physics", Color32::from_rgb(92, 181, 136)),
            ("Game logic", Color32::from_rgb(218, 160, 95)),
        ]
        .into_iter()
        .enumerate()
        {
            ui.horizontal(|ui| {
                ui.add_sized([122., 18.], egui::Label::new(RichText::new(label)));
                ui.add(
                    egui::ProgressBar::new((means[index] / max) as f32)
                        .desired_width(160.)
                        .fill(color),
                );
                ui.monospace(format!(
                    "{:.2} now · {:.2} avg",
                    latest[index], means[index]
                ));
            });
        }
    }
}
