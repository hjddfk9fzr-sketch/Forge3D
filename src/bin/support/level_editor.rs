use egui_macroquad::egui;
use forge3d::{
    level_tools, physics,
    runtime::{Object, Scene, Shape, View},
};
use macroquad::prelude::*;
#[derive(Default, Clone, Copy, PartialEq)]
enum Mode {
    #[default]
    Select,
    Snap,
    Stamp,
    Sculpt,
}
pub(super) struct Tools {
    mode: Mode,
    radius: f32,
    rise: f32,
    spacing: f32,
    last: Option<Vec3>,
    probe_motion: [f32; 3],
    probe_radius: f32,
}
impl Default for Tools {
    fn default() -> Self {
        Self {
            mode: Mode::Select,
            radius: 1.75,
            rise: 0.25,
            spacing: 1.,
            last: None,
            probe_motion: [0., -5., 0.],
            probe_radius: 0.25,
        }
    }
}
impl Tools {
    pub fn active(&self) -> bool {
        self.mode != Mode::Select
    }
    pub fn panel(
        &mut self,
        ui: &mut egui::Ui,
        scene: &mut Scene,
        view: &View,
        selected: &mut Option<usize>,
        status: &mut String,
    ) {
        ui.collapsing("Level brushes", |ui| {
            if ui.button("Create terrain at view target").clicked() {
                match level_tools::terrain(scene, view.target, 32, 0.5) {
                    Ok(id) => {
                        *selected = scene.object_index(id).ok();
                        self.mode = Mode::Sculpt;
                    }
                    Err(e) => *status = e,
                }
            }
            ui.horizontal_wrapped(|ui| {
                for (m, label) in [
                    (Mode::Select, "Select"),
                    (Mode::Snap, "Snap to surface"),
                    (Mode::Stamp, "Place copies"),
                    (Mode::Sculpt, "Sculpt terrain"),
                ] {
                    ui.selectable_value(&mut self.mode, m, label);
                }
            });
            ui.collapsing("Sphere sweep", |ui| {
                super::number(ui, "Probe radius", &mut self.probe_radius, 0.001..=100.);
                super::vector(ui, "Displacement", &mut self.probe_motion, 0.1);
                if ui.button("Sweep from selection or view target").clicked() {
                    let source = selected.and_then(|i| {
                        scene.objects.get(i).map(|o| {
                            (
                                scene.world_transforms()[i].0.w_axis.truncate().to_array(),
                                o.id,
                            )
                        })
                    });
                    *status = match physics::surface_sweep(
                        scene,
                        physics::SweepShape::Sphere(self.probe_radius),
                        source.map_or(view.target, |s| s.0),
                        self.probe_motion,
                        source.map(|s| s.1),
                    ) {
                        Ok(Some(hit)) => {
                            format!("Hit #{} at {:.3} units", hit.object_id, hit.distance)
                        }
                        Ok(None) => "No collider in sweep.".into(),
                        Err(e) => e,
                    };
                }
            });
            if self.mode != Mode::Select {
                super::number(ui, "Stroke spacing", &mut self.spacing, 0.1..=20.);
                if self.mode == Mode::Sculpt {
                    super::number(ui, "Radius", &mut self.radius, 0.05..=100.);
                    super::number(ui, "Raise / lower", &mut self.rise, -10. ..=10.);
                }
                ui.label("Click or drag on a solid collider. Ctrl-Z undoes the stroke.");
            }
        });
    }
    pub fn stroke(
        &mut self,
        scene: &mut Scene,
        selected: Option<usize>,
        origin: Vec3,
        dir: Vec3,
    ) -> Result<(), String> {
        let source = selected.and_then(|i| scene.objects.get(i)).cloned();
        let ignore = if self.mode == Mode::Snap {
            source.as_ref().map(|o| o.id)
        } else {
            None
        };
        let Some(hit) = physics::surface_ray(scene, origin.into(), dir.into(), ignore)? else {
            return Ok(());
        };
        let p = Vec3::from_array(hit.point);
        if self
            .last
            .is_some_and(|last| last.distance(p) < self.spacing)
        {
            return Ok(());
        }
        self.last = Some(p);
        if self.mode == Mode::Sculpt {
            return level_tools::sculpt(scene, hit.object_id, hit.point, self.radius, self.rise);
        }
        let source = source.ok_or("Select a root object to place.")?;
        if source.parent.is_some() || source.shape == Shape::Empty {
            return Err("Choose a visible root shape.".into());
        }
        let (lo, hi) = super::bounds(scene, source.shape);
        let [x, y, z] = source.rotation.map(f32::to_radians);
        let r = Quat::from_euler(EulerRot::XYZ, x, y, z);
        let n = Vec3::from_array(hit.normal);
        let mut support = f32::INFINITY;
        for x in [lo.x, hi.x] {
            for y in [lo.y, hi.y] {
                for z in [lo.z, hi.z] {
                    support =
                        support.min(n.dot(r * (vec3(x, y, z) * Vec3::from_array(source.scale))));
                }
            }
        }
        let position = (p - n * support).to_array();
        if self.mode == Mode::Snap {
            scene.objects[selected.unwrap()].position = position;
        } else {
            let mut o = Object::new(format!("{} copy", source.name), source.shape);
            o.scale = source.scale;
            o.rotation = source.rotation;
            o.surface = source.surface;
            o.position = position;
            scene.add_object(o)?;
        }
        Ok(())
    }
    pub fn input(&mut self, ui: &egui::Ui, response: &egui::Response) -> Option<egui::Pos2> {
        if self.mode == Mode::Select
            || !response.hovered()
            || !ui.input(|i| i.pointer.primary_down())
        {
            self.last = None;
            return None;
        }
        response.interact_pointer_pos()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn drag_stamps_at_spacing_and_snap_uses_bottom_of_shape() {
        let mut scene = Scene::empty();
        let mut floor = Object::new("Ground", Shape::Cube);
        floor.scale = [10., 1., 10.];
        floor.body = Some(physics::Body::default());
        scene.add_object(floor).unwrap();
        let mut o = Object::new("Marker", Shape::Cube);
        o.scale = [1., 2., 1.];
        o.position = [0., 4., 0.];
        scene.add_object(o).unwrap();
        let mut tools = Tools {
            mode: Mode::Stamp,
            ..Default::default()
        };
        for x in [0., 0.2, 2.] {
            tools
                .stroke(&mut scene, Some(1), vec3(x, 5., 0.), Vec3::NEG_Y)
                .unwrap();
        }
        assert_eq!(scene.objects.len(), 4);
        assert_eq!(scene.objects[3].position, [2., 1.5, 0.]);
        tools.mode = Mode::Snap;
        tools.last = None;
        tools
            .stroke(&mut scene, Some(1), vec3(-2., 5., 0.), Vec3::NEG_Y)
            .unwrap();
        assert_eq!(scene.objects[1].position, [-2., 1.5, 0.]);
    }
}
