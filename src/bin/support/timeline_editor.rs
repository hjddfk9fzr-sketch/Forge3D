use egui_macroquad::egui::{self, Ui};
use forge3d::{
    cinematic::{Channel, Cue, Curve, Ease, Key, Timeline},
    runtime::Scene,
};

#[derive(Default)]
pub(super) struct Editor {
    pub preview: bool,
    pub frame: u32,
    target: Option<u64>,
    track: usize,
    event: String,
    sound: String,
}
impl Editor {
    pub fn panel(&mut self, ui: &mut Ui, scene: &mut Scene, view: &forge3d::runtime::View) -> bool {
        let objects: Vec<_> = scene
            .objects
            .iter()
            .map(|o| (o.id, o.name.clone()))
            .collect();
        let mut dirty = false;
        ui.collapsing("Cutscene timeline", |ui| {
            let Some(t) = scene.timeline.as_mut() else {
                if ui.button("Create timeline").clicked() {
                    scene.timeline = Some(Timeline::default());
                    dirty = true
                }
                return;
            };
            ui.horizontal(|ui| {
                dirty |= ui
                    .add(
                        egui::DragValue::new(&mut t.delay)
                            .range(0.0..=3600.)
                            .suffix(" s delay"),
                    )
                    .changed();
                dirty |= ui
                    .add(
                        egui::DragValue::new(&mut t.fps)
                            .range(1..=240)
                            .suffix(" fps"),
                    )
                    .changed();
            });
            let last = t
                .curves
                .iter()
                .flat_map(|c| c.keys.iter().map(|k| k.frame))
                .chain(t.cues.iter().map(|c| c.0))
                .max()
                .unwrap_or(1)
                .max(1);
            dirty |= ui
                .add(
                    egui::DragValue::new(&mut t.frames)
                        .range(last..=100000)
                        .suffix(" frames"),
                )
                .changed();
            if ui.button("Key editor camera at frame").clicked() {
                use Channel::*;
                for (ch, value) in [
                    (X, view.target[0]),
                    (Y, view.target[1]),
                    (Z, view.target[2]),
                    (Pitch, view.pitch),
                    (Yaw, view.yaw),
                    (Distance, view.distance),
                ] {
                    let i = t
                        .curves
                        .iter()
                        .position(|c| c.object.is_none() && c.channel == ch)
                        .unwrap_or_else(|| {
                            t.curves.push(Curve {
                                object: None,
                                channel: ch,
                                keys: vec![],
                            });
                            t.curves.len() - 1
                        });
                    let keys = &mut t.curves[i].keys;
                    match keys.binary_search_by_key(&self.frame, |k| k.frame) {
                        Ok(i) => keys[i].value = value,
                        Err(i) => keys.insert(
                            i,
                            Key {
                                frame: self.frame,
                                value,
                                ease: Ease::Smooth,
                            },
                        ),
                    }
                }
                dirty = true;
            }
            ui.checkbox(&mut self.preview, "Preview in viewport");
            ui.add(egui::Slider::new(&mut self.frame, 0..=t.frames).text("Frame"));
            ui.horizontal(|ui| {
                if ui.button("◀").clicked() {
                    self.frame = self.frame.saturating_sub(1)
                }
                if ui.button("▶").clicked() {
                    self.frame = (self.frame + 1).min(t.frames)
                }
            });
            egui::ComboBox::from_id_salt("timeline-target")
                .selected_text(
                    objects
                        .iter()
                        .find(|o| Some(o.0) == self.target)
                        .map_or("Camera", |o| o.1.as_str()),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.target, None, "Camera");
                    for (id, name) in &objects {
                        ui.selectable_value(&mut self.target, Some(*id), name);
                    }
                });
            ui.menu_button("Add property curve", |ui| {
                use Channel::*;
                for ch in [
                    X, Y, Z, Yaw, Pitch, Distance, Roll, ScaleX, ScaleY, ScaleZ, Blend,
                ] {
                    if (self.target.is_none() && !matches!(ch, X | Y | Z | Yaw | Pitch | Distance))
                        || (self.target.is_some() && ch == Distance)
                    {
                        continue;
                    }
                    if ui.button(format!("{ch:?}")).clicked() {
                        self.track = t
                            .curves
                            .iter()
                            .position(|c| c.object == self.target && c.channel == ch)
                            .unwrap_or_else(|| {
                                t.curves.push(Curve {
                                    object: self.target,
                                    channel: ch,
                                    keys: vec![Key {
                                        frame: self.frame,
                                        value: if matches!(ch, ScaleX | ScaleY | ScaleZ | Distance)
                                        {
                                            1.
                                        } else {
                                            0.
                                        },
                                        ease: Ease::Smooth,
                                    }],
                                });
                                dirty = true;
                                t.curves.len() - 1
                            });
                        ui.close_menu();
                    }
                }
            });
            for (i, c) in t.curves.iter().enumerate() {
                ui.selectable_value(
                    &mut self.track,
                    i,
                    format!(
                        "{} · {:?}",
                        objects
                            .iter()
                            .find(|o| Some(o.0) == c.object)
                            .map_or("Camera", |o| o.1.as_str()),
                        c.channel
                    ),
                );
            }
            if let Some(c) = t.curves.get_mut(self.track) {
                let (r, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), 64.),
                    egui::Sense::hover(),
                );
                let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
                for k in &c.keys {
                    lo = lo.min(k.value);
                    hi = hi.max(k.value)
                }
                let points = (0..=80)
                    .map(|i| {
                        let x = i as f32 / 80.;
                        let y = (c.sample(x * t.frames as f32).unwrap_or(lo) - lo)
                            / (hi - lo).max(0.001);
                        egui::pos2(
                            r.left() + x * r.width(),
                            r.bottom() - 2. - y * (r.height() - 4.),
                        )
                    })
                    .collect();
                ui.painter().add(egui::Shape::line(
                    points,
                    egui::Stroke::new(1.5_f32, ui.visuals().hyperlink_color),
                ));
                let x = r.left() + self.frame as f32 / t.frames as f32 * r.width();
                ui.painter().vline(
                    x,
                    r.y_range(),
                    egui::Stroke::new(1_f32, ui.visuals().text_color()),
                );
                let mut remove = false;
                if let Some(k) = c.keys.iter_mut().find(|k| k.frame == self.frame) {
                    dirty |= ui
                        .add(egui::DragValue::new(&mut k.value).speed(0.05))
                        .changed();
                    ui.horizontal(|ui| {
                        for e in [Ease::Hold, Ease::Linear, Ease::Smooth] {
                            dirty |= ui
                                .selectable_value(&mut k.ease, e, format!("{e:?}"))
                                .changed();
                        }
                    });
                    remove = ui.button("Delete key").clicked()
                } else if ui.button("Insert key here").clicked() {
                    let v = c.sample(self.frame as f32).unwrap_or_default();
                    c.keys.push(Key {
                        frame: self.frame,
                        value: v,
                        ease: Ease::Smooth,
                    });
                    c.keys.sort_by_key(|k| k.frame);
                    dirty = true
                }
                if remove {
                    c.keys.retain(|k| k.frame != self.frame);
                    dirty = true
                }
                if c.keys.is_empty() || ui.button("Delete curve").clicked() {
                    t.curves.remove(self.track);
                    self.track = self.track.saturating_sub(1);
                    dirty = true
                }
            }
            ui.menu_button("Sound at frame", |ui| {
                for name in scene.presentation.sounds.keys() {
                    if ui.button(name).clicked() {
                        self.sound = name.clone();
                        t.cues.push((self.frame, Cue::Sound(self.sound.clone())));
                        dirty = true;
                        ui.close_menu()
                    }
                }
            });
            if let Some(object) = self.target {
                ui.text_edit_singleline(&mut self.event);
                if ui
                    .add_enabled(
                        !self.event.trim().is_empty(),
                        egui::Button::new("Insert event at frame"),
                    )
                    .clicked()
                {
                    t.cues.push((
                        self.frame,
                        Cue::Event {
                            object,
                            name: self.event.clone(),
                        },
                    ));
                    dirty = true
                }
            }
            t.cues.retain(|(f, c)| {
                let mut keep = true;
                ui.horizontal(|ui| {
                    if ui.small_button(format!("{f}")).clicked() {
                        self.frame = *f
                    }
                    ui.label(format!("{c:?}"));
                    if ui.small_button("×").clicked() {
                        keep = false;
                        dirty = true
                    }
                });
                keep
            });
            if ui.button("Remove timeline").clicked() {
                scene.timeline = None;
                self.preview = false;
                dirty = true
            }
        });
        dirty
    }
}

pub fn mixer(
    ui: &mut Ui,
    o: &mut forge3d::runtime::Object,
    model: Option<&forge3d::runtime::Model>,
) -> bool {
    use forge3d::motion::{Ik, Layer};
    let Some(r) = model
        .and_then(|m| m.rig.as_deref())
        .filter(|r| !r.nodes.is_empty() && !r.clips.is_empty())
    else {
        return false;
    };
    let mut dirty = false;
    ui.collapsing("Skeletal mixer", |ui| {
        let mut enabled = o.mixer.is_some();
        if ui.checkbox(&mut enabled, "Enable mixer").changed() {
            o.mixer = enabled.then(Default::default);
            dirty = true
        }
        let Some(m) = &mut o.mixer else { return };
        dirty |= ui
            .add(
                egui::DragValue::new(&mut m.parameter)
                    .speed(0.01)
                    .prefix("Parameter "),
            )
            .changed();
        egui::ComboBox::from_label("Motion root")
            .selected_text(format!("{:?}", m.root))
            .show_ui(ui, |ui| {
                dirty |= ui.selectable_value(&mut m.root, None, "Disabled").changed();
                for (i, n) in r
                    .nodes
                    .iter()
                    .enumerate()
                    .filter(|(_, n)| n.parent.is_none())
                {
                    let _ = n;
                    dirty |= ui
                        .selectable_value(&mut m.root, Some(i), i.to_string())
                        .changed();
                }
            });
        if ui.button("Add blend layer").clicked() {
            m.layers.push(Layer {
                weight: 1.,
                mask: vec![],
                samples: vec![(0., r.clips[0].name.clone())],
            });
            dirty = true
        }
        let mut remove = None;
        for (i, l) in m.layers.iter_mut().enumerate() {
            ui.push_id(i, |ui| {
                dirty |= ui
                    .add(egui::Slider::new(&mut l.weight, 0.0..=1.).text("Layer weight"))
                    .changed();
                ui.collapsing("Joint mask (empty = all)", |ui| {
                    for j in 0..r.nodes.len() {
                        let mut on = l.mask.contains(&j);
                        if ui.checkbox(&mut on, format!("Joint {j}")).changed() {
                            if on {
                                l.mask.push(j)
                            } else {
                                l.mask.retain(|v| *v != j)
                            }
                            dirty = true
                        }
                    }
                });
                for (j, (v, name)) in l.samples.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        dirty |= ui.add(egui::DragValue::new(v).speed(0.01)).changed();
                        egui::ComboBox::from_id_salt(("sample", j))
                            .selected_text(name.as_str())
                            .show_ui(ui, |ui| {
                                for c in &r.clips {
                                    dirty |= ui
                                        .selectable_value(name, c.name.clone(), &c.name)
                                        .changed();
                                }
                            });
                    });
                }
                l.samples.sort_by(|a, b| a.0.total_cmp(&b.0));
                if ui.button("Add blend sample").clicked() {
                    l.samples.push((
                        l.samples.last().map_or(0., |s| s.0 + 1.),
                        r.clips[0].name.clone(),
                    ));
                    dirty = true
                }
                if ui.button("Remove layer").clicked() {
                    remove = Some(i)
                }
            });
        }
        if let Some(i) = remove {
            m.layers.remove(i);
            dirty = true
        }
        if ui.button("Add IK target").clicked() {
            m.ik.push(Ik {
                tip: r.nodes.len() - 1,
                chain: 1,
                target: [0., 1., 0.],
                weight: 1.,
            });
            dirty = true
        }
        m.ik.retain_mut(|ik| {
            dirty |= ui
                .add(
                    egui::DragValue::new(&mut ik.tip)
                        .range(0..=r.nodes.len() - 1)
                        .prefix("Tip "),
                )
                .changed();
            dirty |= ui
                .add(
                    egui::DragValue::new(&mut ik.chain)
                        .range(1..=16)
                        .prefix("Chain "),
                )
                .changed();
            dirty |= super::vector(ui, "Target", &mut ik.target, 0.05);
            dirty |= ui
                .add(egui::Slider::new(&mut ik.weight, 0.0..=1.).text("IK weight"))
                .changed();
            let remove = ui.button("Remove IK target").clicked();
            dirty |= remove;
            !remove
        });
    });
    dirty
}
