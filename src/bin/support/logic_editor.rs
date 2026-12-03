use egui_macroquad::egui::{self, Color32, Ui};
use forge3d::{
    controls::{self, Key},
    runtime::{Object, Scene},
    visual_logic::{Action, Condition, Event, Graph, Rule, Value, Variables},
};

#[derive(Default)]
pub struct Designer {
    selected: usize,
    new_variable: String,
    search: String,
    breaks: std::collections::BTreeSet<(String, String)>,
}

impl Designer {
    pub fn edit(&mut self, ui: &mut Ui, scene: &mut Scene, scene_id: &str) {
        ui.horizontal(|ui| {
            if ui
                .add_enabled(scene.logic.rules.len() < 128, egui::Button::new("Add rule"))
                .clicked()
            {
                let id = (1..)
                    .map(|n| format!("rule-{n}"))
                    .find(|id| scene.logic.rules.iter().all(|r| &r.id != id))
                    .unwrap();
                scene.logic.rules.push(Rule {
                    id,
                    event: Event::Start,
                    conditions: Vec::new(),
                    actions: Vec::new(),
                });
                self.selected = scene.logic.rules.len() - 1;
            }
            if let Err(error) = scene.logic.validate(scene) {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
        });
        let objects = &scene.objects;
        let default_object = objects.first().map_or(0, |object| object.id);
        let graph = &mut scene.logic;
        ui.columns(2, |columns| {
            egui::ScrollArea::vertical()
                .id_salt("rules")
                .max_height(490.)
                .show(&mut columns[0], |ui| self.sidebar(ui, graph));
            egui::ScrollArea::vertical()
                .id_salt("nodes")
                .max_height(490.)
                .show(&mut columns[1], |ui| {
                    let Some(rule) = graph.rules.get_mut(self.selected) else {
                        return;
                    };
                    ui.text_edit_singleline(&mut rule.id);
                    if rule.event != Event::Subgraph {
                        self.breakpoint_toggle(ui, scene_id, &rule.id);
                    }
                    group(ui, "Event", Color32::from_rgb(50, 85, 119), |ui| {
                        event_editor(ui, &mut rule.event, objects, default_object)
                    });
                    arrow(ui);
                    group(ui, "Conditions", Color32::from_rgb(93, 68, 119), |ui| {
                        let mut remove = None;
                        for (index, condition) in rule.conditions.iter_mut().enumerate() {
                            ui.push_id(("condition", index), |ui| {
                                variable_picker(
                                    ui,
                                    &mut condition.variable,
                                    Some(&mut condition.equals),
                                    &graph.variables,
                                );
                                edit_value(ui, &mut condition.equals, false);
                                if ui.small_button("Remove condition").clicked() {
                                    remove = Some(index);
                                }
                            });
                        }
                        if let Some(index) = remove {
                            rule.conditions.remove(index);
                        }
                        if let Some((name, value)) = graph.variables.first_key_value() {
                            if rule.conditions.len() < 16
                                && ui.small_button("Add condition").clicked()
                            {
                                rule.conditions.push(Condition {
                                    variable: name.clone(),
                                    equals: value.clone(),
                                });
                            }
                        }
                    });
                    arrow(ui);
                    group(ui, "Actions", Color32::from_rgb(46, 100, 83), |ui| {
                        let mut remove = None;
                        for (index, action) in rule.actions.iter_mut().enumerate() {
                            ui.push_id(("action", index), |ui| {
                                action_editor(
                                    ui,
                                    action,
                                    objects,
                                    default_object,
                                    &graph.variables,
                                );
                                if ui.small_button("Remove action").clicked() {
                                    remove = Some(index);
                                }
                                ui.separator();
                            });
                        }
                        if let Some(index) = remove {
                            rule.actions.remove(index);
                        }
                        if rule.actions.len() < 16 && ui.small_button("Add action").clicked() {
                            rule.actions.push(Action::Save);
                        }
                    });
                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(self.selected > 0, egui::Button::new("Move earlier"))
                            .clicked()
                        {
                            graph.rules.swap(self.selected - 1, self.selected);
                            self.selected -= 1;
                        }
                        if ui.button("Remove rule").clicked() {
                            graph.rules.remove(self.selected);
                            self.selected = self.selected.min(graph.rules.len().saturating_sub(1));
                        }
                    });
                });
        });
    }

    fn sidebar(&mut self, ui: &mut Ui, graph: &mut Graph) {
        ui.strong("Variables");
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.new_variable)
                    .hint_text("variable-id")
                    .desired_width(120.),
            );
            let name = self.new_variable.trim();
            let valid = !name.is_empty()
                && name.len() <= 80
                && name
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
            if ui
                .add_enabled(
                    valid && !graph.variables.contains_key(name) && graph.variables.len() < 128,
                    egui::Button::new("Add"),
                )
                .clicked()
            {
                graph.variables.insert(name.into(), Value::Bool(false));
                self.new_variable.clear();
            }
        });
        let mut remove = None;
        for (name, value) in &mut graph.variables {
            ui.push_id(name, |ui| {
                ui.collapsing(name, |ui| {
                    edit_value(ui, value, true);
                    if ui.small_button("Remove variable").clicked() {
                        remove = Some(name.clone());
                    }
                });
            });
        }
        if let Some(name) = remove {
            graph.variables.remove(&name);
        }
        ui.separator();
        ui.strong("Rules");
        ui.add(
            egui::TextEdit::singleline(&mut self.search)
                .hint_text("Find references by ID or value"),
        );
        let query = self.search.trim().to_lowercase();
        for (i, rule) in graph.rules.iter().enumerate() {
            if query.is_empty()
                || serde_json::to_string(rule)
                    .unwrap_or_default()
                    .to_lowercase()
                    .contains(&query)
            {
                ui.selectable_value(&mut self.selected, i, &rule.id);
            }
        }
    }

    fn breakpoint_toggle(&mut self, ui: &mut Ui, scene: &str, rule: &str) -> Option<bool> {
        let key = (scene.to_owned(), rule.to_owned());
        let mut enabled = self.breaks.contains(&key);
        if ui.checkbox(&mut enabled, "Breakpoint").changed() {
            if enabled {
                self.breaks.insert(key);
            } else {
                self.breaks.remove(&key);
            }
            Some(enabled)
        } else {
            None
        }
    }

    pub fn attach(&self, play: &mut forge3d::game::GamePlayback) {
        for (scene, rule) in &self.breaks {
            play.breakpoint(scene, rule, true);
        }
    }

    pub fn live(&mut self, ui: &mut Ui, play: &mut forge3d::game::GamePlayback) {
        ui.heading(format!("Scene · {}", play.current()));
        if let Some(rule) = play.stopped_rule() {
            ui.label(format!("Stopped before {rule}"));
            ui.horizontal(|ui| {
                if ui.button("Step rule").clicked() {
                    play.request_resume(true);
                }
                if ui.button("Continue").clicked() {
                    play.request_resume(false);
                }
            });
        }
        let mut change = None;
        ui.label(if play.stopped_rule().is_some() {
            "Debugger paused"
        } else if play.logic_paused() {
            "Game paused by visual logic"
        } else {
            "Game running · last activated rules are highlighted"
        });
        for rule in &play.scene().logic.rules {
            let color = if play.logic_trace().contains(&rule.id) {
                Color32::LIGHT_GREEN
            } else {
                ui.visuals().weak_text_color()
            };
            ui.push_id(&rule.id, |ui| {
                ui.horizontal(|ui| {
                    ui.colored_label(color, &rule.id);
                    if rule.event != Event::Subgraph {
                        if let Some(enabled) = self.breakpoint_toggle(ui, play.current(), &rule.id)
                        {
                            change = Some((rule.id.clone(), enabled));
                        }
                    }
                })
            });
        }
        ui.separator();
        if let Some((id, enabled)) = change {
            play.breakpoint(&play.current().to_owned(), &id, enabled);
        }
        ui.collapsing("Live objects", |ui| {
            egui::ScrollArea::vertical()
                .max_height(220.)
                .show(ui, |ui| {
                    for o in &play.scene().objects {
                        ui.collapsing(format!("{} #{}", o.name, o.id), |ui| {
                            ui.monospace(format!(
                                "position {:?} · visible {}",
                                o.position, o.visible
                            ));
                            for (name, component) in &o.components {
                                ui.monospace(format!("{name}: {component:?}"));
                            }
                        });
                    }
                });
        });
        for (name, value) in play.variables() {
            ui.monospace(format!("{name} = {value}"));
        }
    }
}

fn group(ui: &mut Ui, title: &str, color: Color32, body: impl FnOnce(&mut Ui)) {
    egui::Frame::new()
        .stroke(egui::Stroke::new(1_f32, color))
        .inner_margin(8.)
        .corner_radius(4)
        .show(ui, |ui| {
            ui.strong(title);
            body(ui);
        });
}

fn arrow(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(20., 16.), egui::Sense::hover());
    ui.painter().arrow(
        rect.center_top() + egui::vec2(0., 1.),
        egui::vec2(0., 13.),
        egui::Stroke::new(1.5_f32, Color32::GRAY),
    );
}

fn edit_value(ui: &mut Ui, value: &mut Value, choose_type: bool) {
    let kind = match value {
        Value::Bool(_) => "Boolean",
        Value::Integer(_) => "Integer",
        Value::Text(_) => "Text",
    };
    if choose_type {
        egui::ComboBox::from_id_salt("value-type")
            .selected_text(kind)
            .show_ui(ui, |ui| {
                for (label, new_value) in [
                    ("Boolean", Value::Bool(false)),
                    ("Integer", Value::Integer(0)),
                    ("Text", Value::Text(String::new())),
                ] {
                    if ui.selectable_label(kind == label, label).clicked() && kind != label {
                        *value = new_value;
                    }
                }
            });
    }
    match value {
        Value::Bool(value) => {
            ui.checkbox(value, "True");
        }
        Value::Integer(value) => {
            ui.add(egui::DragValue::new(value));
        }
        Value::Text(value) => {
            ui.text_edit_singleline(value);
        }
    }
}

fn variable_picker(
    ui: &mut Ui,
    name: &mut String,
    value: Option<&mut Value>,
    variables: &Variables,
) {
    egui::ComboBox::from_id_salt("variable")
        .selected_text(if name.is_empty() {
            "Choose variable"
        } else {
            name.as_str()
        })
        .show_ui(ui, |ui| {
            for key in variables.keys() {
                ui.selectable_value(name, key.clone(), key);
            }
        });
    if let (Some(value), Some(initial)) = (value, variables.get(name)) {
        if std::mem::discriminant(value) != std::mem::discriminant(initial) {
            *value = initial.clone();
        }
    }
}

fn object_picker(ui: &mut Ui, label: &str, id: &mut u64, objects: &[Object]) {
    item_picker(ui, label, &mut Some(*id), objects, false, |new| {
        *id = new.unwrap_or(0)
    });
}

fn item_picker(
    ui: &mut Ui,
    label: &str,
    id: &mut Option<u64>,
    objects: &[Object],
    optional: bool,
    updated: impl FnOnce(Option<u64>),
) {
    let name = objects.iter().find(|o| Some(o.id) == *id).map_or(
        if optional {
            "Any object"
        } else {
            "Choose object"
        },
        |o| &o.name,
    );
    egui::ComboBox::from_label(label)
        .selected_text(name)
        .show_ui(ui, |ui| {
            if optional {
                ui.selectable_value(id, None, "Any object");
            }
            for object in objects {
                ui.selectable_value(
                    id,
                    Some(object.id),
                    format!("{} #{}", object.name, object.id),
                );
            }
        });
    updated(*id);
}

fn event_editor(ui: &mut Ui, event: &mut Event, objects: &[Object], object: u64) {
    let names = [
        "Scene start",
        "Keyboard press",
        "Game action",
        "Collision / trigger",
        "Timer",
        "UI button",
        "Animation marker",
        "Reusable subgraph",
    ];
    let current = match event {
        Event::Subgraph => 7,
        Event::Start => 0,
        Event::Key { .. } => 1,
        Event::Input { .. } => 2,
        Event::Contact { .. } => 3,
        Event::Timer { .. } => 4,
        Event::Ui { .. } => 5,
        Event::Animation { .. } => 6,
    };
    let mut choice = current;
    egui::ComboBox::from_id_salt("event")
        .selected_text(names[current])
        .show_ui(ui, |ui| {
            for (i, label) in names.into_iter().enumerate() {
                ui.selectable_value(&mut choice, i, label);
            }
        });
    if choice != current {
        *event = match choice {
            1 => Event::Key { key: Key::E },
            2 => Event::Input {
                action: controls::Action::Interact,
            },
            3 => Event::Contact {
                object,
                other: None,
                enter: true,
                sensor: true,
            },
            4 => Event::Timer { seconds: 1. },
            5 => Event::Ui {
                button: String::new(),
            },
            6 => Event::Animation {
                object,
                marker: String::new(),
            },
            7 => Event::Subgraph,
            _ => Event::Start,
        };
    }
    match event {
        Event::Start | Event::Subgraph => {}
        Event::Key { key } => {
            egui::ComboBox::from_id_salt("key")
                .selected_text(key.name())
                .show_ui(ui, |ui| {
                    for &item in Key::ALL {
                        ui.selectable_value(key, item, item.name());
                    }
                });
        }
        Event::Input { action } => {
            ui.radio_value(action, controls::Action::Interact, "Interact");
            ui.radio_value(action, controls::Action::Jump, "Jump");
        }
        Event::Contact {
            object,
            other,
            enter,
            sensor,
        } => {
            object_picker(ui, "Object", object, objects);
            item_picker(ui, "Other", other, objects, true, |_| {});
            ui.checkbox(enter, "On enter");
            ui.checkbox(sensor, "Sensor event");
        }
        Event::Timer { seconds } => {
            super::number(ui, "Seconds", seconds, 0.01..=3600.);
        }
        Event::Ui { button } => {
            ui.add(egui::TextEdit::singleline(button).hint_text("Button ID"));
        }
        Event::Animation { object, marker } => {
            object_picker(ui, "Object", object, objects);
            ui.add(egui::TextEdit::singleline(marker).hint_text("Marker name"));
        }
    }
}

fn action_editor(
    ui: &mut Ui,
    action: &mut Action,
    objects: &[Object],
    object: u64,
    variables: &Variables,
) {
    let names = [
        "Set variable",
        "Add integer",
        "Set visibility",
        "Move object",
        "Play animation",
        "Play sound",
        "Pause / resume",
        "Save game",
        "Switch scene",
        "Rust action",
        "Call subgraph",
        "Travel via loading scene",
        "Despawn subtree",
        "Preload scene",
        "Unload preloaded scene",
    ];
    let current = match action {
        Action::Set { .. } => 0,
        Action::Add { .. } => 1,
        Action::Visible { .. } => 2,
        Action::Position { .. } => 3,
        Action::Animation { .. } => 4,
        Action::Sound { .. } => 5,
        Action::Pause { .. } => 6,
        Action::Save => 7,
        Action::Scene { .. } => 8,
        Action::Rust { .. } => 9,
        Action::Call { .. } => 10,
        Action::Travel { .. } => 11,
        Action::Despawn { .. } => 12,
        Action::Preload { .. } => 13,
        Action::Unload { .. } => 14,
    };
    let mut choice = current;
    egui::ComboBox::from_id_salt("action")
        .selected_text(names[current])
        .show_ui(ui, |ui| {
            for (i, label) in names.into_iter().enumerate() {
                ui.selectable_value(&mut choice, i, label);
            }
        });
    if choice != current {
        *action = match choice {
            0 => Action::Set {
                variable: String::new(),
                value: Value::Bool(false),
            },
            1 => Action::Add {
                variable: String::new(),
                amount: 1,
            },
            2 => Action::Visible {
                object,
                visible: true,
            },
            3 => Action::Position {
                object,
                xyz: [0.; 3],
            },
            4 => Action::Animation {
                object,
                clip: String::new(),
            },
            5 => Action::Sound { cue: String::new() },
            6 => Action::Pause { paused: true },
            8 => Action::Scene { id: String::new() },
            10 => Action::Call { id: String::new() },
            11 => Action::Travel {
                id: String::new(),
                loading: "loading".into(),
            },
            12 => Action::Despawn { object },
            13 => Action::Preload { id: String::new() },
            14 => Action::Unload { id: String::new() },
            9 => Action::Rust {
                name: String::new(),
                object,
                value: Value::Bool(false),
            },
            _ => Action::Save,
        };
    }
    match action {
        Action::Set { variable, value } => {
            variable_picker(ui, variable, Some(value), variables);
            edit_value(ui, value, false);
        }
        Action::Add { variable, amount } => {
            variable_picker(ui, variable, None, variables);
            ui.add(egui::DragValue::new(amount));
        }
        Action::Visible { object, visible } => {
            object_picker(ui, "Object", object, objects);
            ui.checkbox(visible, "Visible");
        }
        Action::Position { object, xyz } => {
            object_picker(ui, "Object", object, objects);
            super::vector(ui, "Position", xyz, 0.1);
        }
        Action::Animation { object, clip } => {
            object_picker(ui, "Object", object, objects);
            ui.add(egui::TextEdit::singleline(clip).hint_text("Clip name"));
        }
        Action::Sound { cue } => {
            ui.add(egui::TextEdit::singleline(cue).hint_text("Sound cue"));
        }
        Action::Pause { paused } => {
            ui.checkbox(paused, "Paused");
        }
        Action::Despawn { object } => object_picker(ui, "Object", object, objects),
        Action::Call { id } => {
            ui.add(egui::TextEdit::singleline(id).hint_text("Subgraph rule ID"));
        }
        Action::Travel { id, loading } => {
            ui.add(egui::TextEdit::singleline(id).hint_text("Destination ID"));
            ui.add(egui::TextEdit::singleline(loading).hint_text("Loading scene ID"));
        }
        Action::Scene { id } | Action::Preload { id } | Action::Unload { id } => {
            ui.add(egui::TextEdit::singleline(id).hint_text("Scene ID"));
        }
        Action::Rust {
            name,
            object,
            value,
        } => {
            ui.add(egui::TextEdit::singleline(name).hint_text("Registered Rust action"));
            object_picker(ui, "Object", object, objects);
            edit_value(ui, value, true);
        }
        Action::Save => {}
    }
}
