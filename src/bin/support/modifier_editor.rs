use egui_macroquad::egui;
use forge3d::{
    modifier::{Behavior, Modifier},
    runtime::Object,
};

pub(super) fn show(ui: &mut egui::Ui, object: &mut Object) -> bool {
    let mut dirty = false;
    ui.push_id(("modifiers", object.id), |ui| {
        ui.horizontal(|ui| {
            ui.strong("Modifiers");
            if object.modifiers.len() < 64 {
                ui.menu_button("+ Add modifier", |ui| {
                    for behavior in Behavior::choices() {
                        if ui.button(behavior.name()).clicked() {
                            object.modifiers.push(Modifier {
                                enabled: true,
                                behavior,
                            });
                            dirty = true;
                            ui.close_menu();
                        }
                    }
                });
            }
        });
        let count = object.modifiers.len();
        let mut reorder = None;
        let mut remove = None;
        for (i, m) in object.modifiers.iter_mut().enumerate() {
            ui.push_id(i, |ui| {
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        dirty |= ui.checkbox(&mut m.enabled, m.behavior.name()).changed();
                        ui.menu_button("Edit", |ui| {
                            if ui
                                .add_enabled(i > 0, egui::Button::new("Move up"))
                                .clicked()
                            {
                                reorder = Some((i, i - 1));
                                ui.close_menu()
                            }
                            if ui
                                .add_enabled(i + 1 < count, egui::Button::new("Move down"))
                                .clicked()
                            {
                                reorder = Some((i, i + 1));
                                ui.close_menu()
                            }
                            if ui.button("Reset values").clicked() {
                                m.behavior = Behavior::choices()
                                    .into_iter()
                                    .find(|b| b.name() == m.behavior.name())
                                    .unwrap();
                                dirty = true;
                                ui.close_menu()
                            }
                            if ui.button("Remove").clicked() {
                                remove = Some(i);
                                ui.close_menu()
                            }
                        });
                    });
                    match &mut m.behavior {
                        Behavior::Rotate { degrees_per_second } => {
                            dirty |=
                                super::vector(ui, "Angular speed (°/s)", degrees_per_second, 0.5)
                        }
                        Behavior::Move {
                            units_per_second,
                            local,
                        } => {
                            dirty |=
                                super::vector(ui, "Velocity (units/s)", units_per_second, 0.05);
                            dirty |= ui.checkbox(local, "Object axes").changed();
                        }
                        Behavior::LimitPosition { min, max } => {
                            if super::vector(ui, "Minimum", min, 0.05) {
                                for i in 0..3 {
                                    max[i] = max[i].max(min[i])
                                }
                                dirty = true
                            }
                            if super::vector(ui, "Maximum", max, 0.05) {
                                for i in 0..3 {
                                    min[i] = min[i].min(max[i])
                                }
                                dirty = true
                            }
                        }
                    }
                });
            });
        }
        if let Some((a, b)) = reorder {
            object.modifiers.swap(a, b);
            dirty = true
        }
        if let Some(i) = remove {
            object.modifiers.remove(i);
            dirty = true
        }
    });
    dirty
}
