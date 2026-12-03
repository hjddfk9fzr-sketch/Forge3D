use egui_macroquad::egui::{self, PointerButton, Response, Ui};
use forge3d::{
    canvas2d::{Atlas, Body, BodyKind, Sprite, MAX_ATLASES, MAX_HEIGHT, MAX_LAYERS, MAX_WIDTH},
    runtime::{Object, Scene, View},
};
use std::{fs::File, io::Read, path::Path};

pub(super) struct Tools {
    pub painting: bool,
    layer: usize,
    brush: u16,
    stamp: String,
    stamp_name: String,
    stamp_rows: String,
    file: String,
    id: String,
    frame_size: [u16; 2],
    feedback: String,
    stroke: Option<([i32; 2], u16)>,
}

impl Default for Tools {
    fn default() -> Self {
        Self {
            painting: false,
            layer: 0,
            brush: 1,
            stamp: String::new(),
            stamp_name: String::new(),
            stamp_rows: "1 1\n1 1".into(),
            file: String::new(),
            id: String::new(),
            frame_size: [16, 16],
            feedback: String::new(),
            stroke: None,
        }
    }
}

impl Tools {
    pub fn inspector(
        &mut self,
        ui: &mut Ui,
        scene: &mut Scene,
        view: &View,
        selected: Option<usize>,
        folder: &Path,
    ) {
        let canvas = scene.canvas2d.as_mut().unwrap();
        egui::CollapsingHeader::new("Canvas and camera").show(ui, |ui| {
            ui.text_edit_singleline(&mut scene.title);
            let mut width = canvas.width;
            let mut height = canvas.height;
            ui.horizontal(|ui| {
                ui.label("Tiles");
                ui.add(egui::DragValue::new(&mut width).range(1..=MAX_WIDTH));
                ui.add(egui::DragValue::new(&mut height).range(1..=MAX_HEIGHT));
            });
            canvas.resize(width, height);
            ui.color_edit_button_srgba_unmultiplied(&mut canvas.background);
            ui.add(
                egui::DragValue::new(&mut canvas.pixels_per_unit)
                    .range(0..=256)
                    .prefix("Pixels per tile (0 = free zoom) "),
            );
            number(ui, "Gravity", &mut canvas.gravity, 0. ..=200.);
            size(
                ui,
                "Camera X / Y",
                &mut scene.camera.target[..2],
                -5000. ..=5000.,
            );
            number(ui, "View height", &mut scene.camera.distance, 0.25..=500.);
            if ui.button("Use editor camera").clicked() {
                scene.camera = view.clone();
            }
        });
        egui::CollapsingHeader::new("Tile brush")
            .default_open(true)
            .show(ui, |ui| {
                self.layer = self.layer.min(canvas.layers.len().saturating_sub(1));
                if ui
                    .add_enabled(
                        canvas.layers.len() < MAX_LAYERS,
                        egui::Button::new("Add layer"),
                    )
                    .clicked()
                {
                    canvas.add_layer("New layer", false);
                    self.layer = canvas.layers.len() - 1;
                }
                egui::ComboBox::from_id_salt("tile-layer")
                    .selected_text(canvas.layers.get(self.layer).map_or("Empty", |l| &l.name))
                    .show_ui(ui, |ui| {
                        for (index, layer) in canvas.layers.iter().enumerate() {
                            ui.selectable_value(&mut self.layer, index, &layer.name);
                        }
                    });
                let Some(layer) = canvas.layers.get_mut(self.layer) else {
                    return;
                };
                ui.text_edit_singleline(&mut layer.name);
                ui.checkbox(&mut layer.solid, "Solid");
                ui.add(egui::DragValue::new(&mut layer.depth).prefix("Order "));
                let choice = atlas_picker(
                    ui,
                    "tile-atlas",
                    layer.atlas.as_deref(),
                    &canvas.atlases,
                    true,
                );
                if let Some(choice) = choice {
                    layer.atlas = choice;
                }
                let max = layer.atlas.as_ref().map_or(1, |id| {
                    canvas.atlases[id].frames().min(usize::from(u16::MAX)) as u16
                });
                if layer.solid {
                    layer.parallax = 1.;
                } else {
                    number(ui, "Parallax", &mut layer.parallax, 0. ..=2.);
                }
                let mut autotile = layer.autotile.is_some() && max >= 16;
                ui.add_enabled(
                    max >= 16,
                    egui::Checkbox::new(&mut autotile, "Autotile (16 adjacency frames)"),
                );
                if autotile {
                    let first = layer.autotile.get_or_insert(1);
                    *first = (*first).min(max - 15);
                    ui.add(
                        egui::DragValue::new(first)
                            .range(1..=max - 15)
                            .prefix("First variant "),
                    );
                } else {
                    layer.autotile = None;
                }
                if self.painting {
                    ui.label("Left drag paints. Right drag erases.");
                }
                self.brush = self.brush.clamp(1, max);
                ui.add(
                    egui::DragValue::new(&mut self.brush)
                        .range(1..=max)
                        .prefix("Tile "),
                );
                if layer.atlas.is_none() {
                    ui.color_edit_button_srgba_unmultiplied(&mut layer.color);
                }
                if ui.button("Remove layer").clicked() {
                    canvas.layers.remove(self.layer);
                } else if layer.atlas.is_some() {
                    for cell in &mut layer.cells {
                        *cell = (*cell).min(max);
                    }
                }
            });
        ui.collapsing("Custom tile brushes", |ui| {
            egui::ComboBox::from_label("Active brush")
                .selected_text(if self.stamp.is_empty() {
                    "Single tile"
                } else {
                    &self.stamp
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.stamp, String::new(), "Single tile");
                    for (key, brush) in &canvas.brushes {
                        if ui
                            .selectable_value(&mut self.stamp, key.clone(), key)
                            .clicked()
                        {
                            self.stamp_name = key.clone();
                            self.stamp_rows = brush
                                .tiles
                                .chunks(usize::from(brush.width).max(1))
                                .map(|row| {
                                    row.iter().map(u16::to_string).collect::<Vec<_>>().join(" ")
                                })
                                .collect::<Vec<_>>()
                                .join("\n");
                        }
                    }
                });
            ui.add(egui::TextEdit::singleline(&mut self.stamp_name).hint_text("Brush ID"));
            ui.label("Rows of tile IDs, separated by spaces. Zero skips a cell.");
            ui.text_edit_multiline(&mut self.stamp_rows);
            if ui.button("Save brush").clicked() {
                let name = self.stamp_name.trim();
                let rows: Result<Vec<Vec<u16>>, _> = self
                    .stamp_rows
                    .lines()
                    .map(|line| line.split_whitespace().map(str::parse).collect())
                    .collect();
                match rows {
                    Ok(rows)
                        if !name.is_empty()
                            && name.len() <= 80
                            && name.bytes().all(|b| {
                                b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'
                            })
                            && (canvas.brushes.len() < 64 || canvas.brushes.contains_key(name))
                            && (1..=16).contains(&rows.len())
                            && (1..=16).contains(&rows[0].len())
                            && rows.iter().all(|r| r.len() == rows[0].len()) =>
                    {
                        canvas.brushes.insert(
                            name.into(),
                            forge3d::canvas2d::Brush {
                                width: rows[0].len() as u16,
                                tiles: rows.into_iter().flatten().collect(),
                            },
                        );
                        self.stamp = name.into();
                        self.feedback.clear();
                    }
                    _ => {
                        self.feedback =
                            "Use a lowercase brush ID and a rectangular pattern up to 16 × 16."
                                .into()
                    }
                }
            }
            if !self.stamp.is_empty() && ui.button("Remove active brush").clicked() {
                canvas.brushes.remove(&self.stamp);
                self.stamp.clear();
            }
            if !self.feedback.is_empty() {
                ui.label(&self.feedback);
            }
        });
        ui.collapsing("Lights and particles", |ui| {
            if canvas.lights.len() < 32 && ui.button("Add point light").clicked() {
                canvas.lights.push(forge3d::canvas2d::Light {
                    position: [view.target[0], view.target[1]],
                    radius: 4.,
                    color: [255, 205, 125, 155],
                    shadows: true,
                });
            }
            let mut remove = None;
            for (i, l) in canvas.lights.iter_mut().enumerate() {
                ui.push_id(("light", i), |ui| {
                    size(ui, "Light X / Y", &mut l.position, -5000. ..=5000.);
                    number(ui, "Radius", &mut l.radius, 0.05..=64.);
                    ui.color_edit_button_srgba_unmultiplied(&mut l.color);
                    ui.checkbox(&mut l.shadows, "Cast shadows");
                    if ui.small_button("Remove light").clicked() {
                        remove = Some(i);
                    }
                });
            }
            if let Some(i) = remove {
                canvas.lights.remove(i);
            }
            if canvas.emitters.len() < 32 && ui.button("Add particle emitter").clicked() {
                canvas.emitters.push(forge3d::canvas2d::Emitter {
                    position: [view.target[0], view.target[1]],
                    velocity: [0., -1.],
                    spread: 0.5,
                    lifetime: 2.,
                    count: 24,
                    color: [255, 195, 112, 220],
                });
            }
            let mut remove = None;
            for (i, e) in canvas.emitters.iter_mut().enumerate() {
                ui.push_id(("emitter", i), |ui| {
                    size(ui, "Emitter X / Y", &mut e.position, -5000. ..=5000.);
                    size(ui, "Velocity", &mut e.velocity, -100. ..=100.);
                    number(ui, "Spread", &mut e.spread, 0. ..=100.);
                    number(ui, "Lifetime", &mut e.lifetime, 0.05..=60.);
                    ui.add(
                        egui::DragValue::new(&mut e.count)
                            .range(0..=256)
                            .prefix("Particles "),
                    );
                    ui.color_edit_button_srgba_unmultiplied(&mut e.color);
                    if ui.small_button("Remove emitter").clicked() {
                        remove = Some(i);
                    }
                });
            }
            if let Some(i) = remove {
                canvas.emitters.remove(i);
            }
        });
        egui::CollapsingHeader::new("Import sprite atlas").show(ui, |ui| {
            ui.add(egui::TextEdit::singleline(&mut self.file).hint_text("PNG path"));
            ui.add(egui::TextEdit::singleline(&mut self.id).hint_text("Atlas ID"));
            ui.horizontal(|ui| {
                ui.label("Frame pixels");
                for value in &mut self.frame_size {
                    ui.add(egui::DragValue::new(value).range(1..=2048));
                }
            });
            if ui
                .add_enabled(
                    canvas.atlases.len() < MAX_ATLASES,
                    egui::Button::new("Import"),
                )
                .clicked()
            {
                let id = self.id.trim();
                self.feedback = if canvas.atlases.contains_key(id) {
                    "An atlas with this ID already exists.".into()
                } else {
                    match read_atlas(&folder.join(self.file.trim()), id, self.frame_size) {
                        Ok(atlas) => {
                            let frames = atlas.frames();
                            canvas.atlases.insert(id.into(), atlas);
                            format!("{frames} frames imported.")
                        }
                        Err(error) => error,
                    }
                };
            }
            if !self.feedback.is_empty() {
                ui.label(&self.feedback);
            }
        });
        if let Some(object) = selected.and_then(|index| scene.objects.get_mut(index)) {
            ui.separator();
            ui.text_edit_singleline(&mut object.name);
            ui.checkbox(&mut object.visible, "Visible");
            size(
                ui,
                "Position X / Y",
                &mut object.position[..2],
                -5000. ..=5000.,
            );
            if let Some(sprite) = &mut object.sprite2d {
                if let Some(Some(id)) = atlas_picker(
                    ui,
                    "sprite-atlas",
                    Some(&sprite.atlas),
                    &canvas.atlases,
                    false,
                ) {
                    sprite.atlas = id;
                    sprite.first = 0;
                    sprite.frames = 1;
                }
                let max = canvas.atlases[&sprite.atlas].frames();
                ui.add(
                    egui::DragValue::new(&mut sprite.first)
                        .range(0..=(max - 1).min(65535) as u16)
                        .prefix("First frame "),
                );
                let limit = (max - usize::from(sprite.first)).min(65535) as u16;
                sprite.frames = sprite.frames.clamp(1, limit);
                ui.add(
                    egui::DragValue::new(&mut sprite.frames)
                        .range(1..=limit)
                        .prefix("Frames "),
                );
                number(ui, "Frames per second", &mut sprite.fps, 0. ..=120.);
                ui.add(egui::DragValue::new(&mut sprite.depth).prefix("Order "));
                size(ui, "Sprite size", &mut sprite.size, 0.01..=128.);
                if ui.button("Remove sprite").clicked() {
                    object.sprite2d = None;
                }
            } else if let Some(id) = canvas.atlases.keys().next() {
                if ui.button("Add sprite").clicked() {
                    object.sprite2d = Some(Sprite {
                        atlas: id.clone(),
                        first: 0,
                        frames: 1,
                        fps: 0.,
                        depth: 1,
                        size: [1., 1.],
                    });
                }
            }
            ui.separator();
            if let Some(body) = &mut object.body2d {
                egui::ComboBox::from_label("Body")
                    .selected_text(format!("{:?}", body.kind))
                    .show_ui(ui, |ui| {
                        for kind in [
                            BodyKind::Static,
                            BodyKind::Dynamic,
                            BodyKind::Character,
                            BodyKind::Sensor,
                        ] {
                            ui.selectable_value(&mut body.kind, kind, format!("{kind:?}"));
                        }
                    });
                size(ui, "Body size", &mut body.size, 0.01..=32.);
                ui.collapsing("Collider and material", |ui| {
                    number(ui, "Friction", &mut body.material.friction, 0. ..=4.);
                    number(ui, "Bounce", &mut body.material.restitution, 0. ..=1.);
                    number(ui, "Density", &mut body.material.density, 0.01..=1000.);
                    if body.polygon.is_empty() {
                        if ui.button("Add convex polygon").clicked() {
                            let [w, h] = body.size;
                            body.polygon =
                                vec![[-w / 2., h / 2.], [w / 2., -h / 2.], [w / 2., h / 2.]];
                        }
                    } else {
                        for (i, p) in body.polygon.iter_mut().enumerate() {
                            size(ui, &format!("Vertex {}", i + 1), p, -32. ..=32.);
                        }
                        if body.polygon.len() < 16 && ui.button("Split last edge").clicked() {
                            let a = body.polygon[0];
                            let b = *body.polygon.last().unwrap();
                            body.polygon
                                .push([(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5]);
                        }
                        if body.polygon.len() > 3 && ui.button("Remove last vertex").clicked() {
                            body.polygon.pop();
                        }
                        if ui.button("Use box").clicked() {
                            body.polygon.clear();
                        }
                    }
                });
                if body.kind == BodyKind::Dynamic {
                    size(ui, "Initial velocity", &mut body.velocity, -100. ..=100.);
                    let mut pinned = body.hinge.is_some();
                    ui.checkbox(&mut pinned, "Revolute joint to world");
                    if pinned {
                        let anchor = body
                            .hinge
                            .get_or_insert([object.position[0], object.position[1] - 1.]);
                        size(ui, "Pivot X / Y", anchor, -5000. ..=5000.);
                    } else {
                        body.hinge = None;
                    }
                } else {
                    body.hinge = None;
                }
                if body.kind == BodyKind::Character {
                    number(ui, "Move speed", &mut object.speed, 0. ..=100.);
                    number(ui, "Jump speed", &mut body.jump_speed, 0. ..=100.);
                }
                if ui.button("Remove 2D body").clicked() {
                    object.body2d = None;
                }
            } else if ui
                .add_enabled(object.parent.is_none(), egui::Button::new("Add 2D body"))
                .clicked()
            {
                object.body2d = Some(Body::default());
            }
        }
    }

    pub fn viewport(
        &mut self,
        ui: &Ui,
        response: &Response,
        scene: &mut Scene,
        view: &mut View,
        selected: &mut Option<usize>,
    ) {
        let (delta, scroll) = ui.input(|i| (i.pointer.delta(), i.raw_scroll_delta.y));
        let scale = view.distance / response.rect.height().max(1.);
        if response.dragged_by(PointerButton::Middle) {
            view.target[0] -= delta.x * scale;
            view.target[1] -= delta.y * scale;
        }
        if response.hovered() && scroll != 0. {
            view.distance = (view.distance * (-scroll * 0.006).exp()).clamp(0.25, 500.);
        }
        let Some(pointer) = response.interact_pointer_pos() else {
            self.stroke = None;
            return;
        };
        let canvas = scene.canvas2d.as_ref().unwrap();
        let area = canvas.view_area(
            macroquad::prelude::Vec3::from_array(view.target),
            view.distance,
            response.rect.aspect_ratio(),
            response.rect.height() * ui.ctx().pixels_per_point(),
        );
        let local = pointer - response.rect.min;
        let mut point = [
            area.x + local.x * area.w / response.rect.width(),
            area.y + local.y * area.h / response.rect.height(),
        ];
        if self.painting {
            let parallax = canvas.layers.get(self.layer).map_or(1., |l| l.parallax);
            point[0] -= (area.x + area.w * 0.5) * (1. - parallax);
            point[1] -= (area.y + area.h * 0.5) * (1. - parallax);
        }
        if self.painting {
            let tile =
                if response.secondary_clicked() || response.dragged_by(PointerButton::Secondary) {
                    0
                } else if response.clicked() || response.dragged_by(PointerButton::Primary) {
                    self.brush
                } else {
                    self.stroke = None;
                    return;
                };
            if !response.rect.contains(pointer) {
                self.stroke = None;
                return;
            }
            let canvas = scene.canvas2d.as_mut().unwrap();
            let end = [point[0].floor() as i32, point[1].floor() as i32];
            let start = self
                .stroke
                .filter(|(_, last_tile)| *last_tile == tile)
                .map_or(end, |(cell, _)| cell);
            let dx = end[0] - start[0];
            let dy = end[1] - start[1];
            let steps = dx.abs().max(dy.abs()).clamp(1, 1024);
            let stamp = canvas.brushes.get(&self.stamp).cloned();
            for i in 0..=steps {
                if let Some(b) = &stamp {
                    canvas.stamp(
                        self.layer,
                        start[0] + dx * i / steps,
                        start[1] + dy * i / steps,
                        b,
                        tile == 0,
                    );
                    continue;
                }
                canvas.paint(
                    self.layer,
                    start[0] + dx * i / steps,
                    start[1] + dy * i / steps,
                    tile,
                );
            }
            self.stroke = Some((end, tile));
        } else if response.clicked() {
            let transforms = scene.world_transforms();
            *selected = scene
                .objects
                .iter()
                .enumerate()
                .filter(|(index, object)| {
                    let (matrix, visible) = transforms[*index];
                    let center = matrix.w_axis;
                    let [w, h] = object
                        .sprite2d
                        .as_ref()
                        .map_or([1., 1.], |sprite| sprite.size);
                    visible
                        && (point[0] - center.x).abs()
                            <= w * matrix.x_axis.truncate().length() * 0.5
                        && (point[1] - center.y).abs()
                            <= h * matrix.y_axis.truncate().length() * 0.5
                })
                .max_by_key(|(_, o)| o.sprite2d.as_ref().map_or(0, |sprite| sprite.depth))
                .map(|(index, _)| index);
        }
    }
}

fn atlas_picker(
    ui: &mut Ui,
    label: &str,
    current: Option<&str>,
    atlases: &std::collections::BTreeMap<String, Atlas>,
    allow_color: bool,
) -> Option<Option<String>> {
    let mut choice = None;
    egui::ComboBox::from_id_salt(label)
        .selected_text(current.unwrap_or("Solid color"))
        .show_ui(ui, |ui| {
            if allow_color
                && ui
                    .selectable_label(current.is_none(), "Solid color")
                    .clicked()
            {
                choice = Some(None);
            }
            for id in atlases.keys() {
                if ui.selectable_label(current == Some(id), id).clicked() {
                    choice = Some(Some(id.clone()));
                }
            }
        });
    choice
}

fn read_atlas(
    path: &Path,
    id: &str,
    [frame_width, frame_height]: [u16; 2],
) -> Result<Atlas, String> {
    if id.is_empty()
        || id.len() > 80
        || !id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return Err("Use lowercase letters, digits, or hyphens for the atlas ID.".into());
    }
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take(8 * 1024 * 1024 + 1).read_to_end(&mut bytes))
        .map_err(|err| err.to_string())?;
    let atlas = Atlas {
        png: bytes.into(),
        frame_width,
        frame_height,
    };
    if atlas.frames() == 0 {
        return Err("Use a PNG up to 2048 × 2048 and 8 MiB with evenly sized frames.".into());
    }
    image::load_from_memory_with_format(&atlas.png, image::ImageFormat::Png)
        .map_err(|err| err.to_string())?;
    Ok(atlas)
}

fn size(ui: &mut Ui, label: &str, values: &mut [f32], range: std::ops::RangeInclusive<f32>) {
    ui.horizontal(|ui| {
        ui.label(label);
        for value in values {
            ui.add(egui::DragValue::new(value).speed(0.05).range(range.clone()));
        }
    });
}

fn number(ui: &mut Ui, label: &str, value: &mut f32, range: std::ops::RangeInclusive<f32>) {
    ui.add(
        egui::DragValue::new(value)
            .speed(0.05)
            .prefix(format!("{label} "))
            .range(range),
    );
}

pub(super) fn new_object(view: &View) -> Object {
    let mut object = Object::new("2D object", forge3d::runtime::Shape::Empty);
    object.position = [view.target[0], view.target[1], 0.];
    object
}
