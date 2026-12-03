//! A bounded, multi-level navigation mesh baked from static 3D colliders.
use crate::runtime::Scene;
use macroquad::prelude::*;
use serde::{Deserialize, Serialize};
use std::{
    cmp::Reverse,
    collections::{BTreeSet, BinaryHeap, HashMap},
};

const MAX_CELLS: usize = 32_768;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Agent {
    pub goal: [f32; 3],
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bake {
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub cell: f32,
    pub radius: f32,
    pub height: f32,
    pub step: f32,
    pub slope_degrees: f32,
    pub mask: u32,
}

impl Default for Bake {
    fn default() -> Self {
        Self {
            min: [-10., -1., -10.],
            max: [10., 3., 10.],
            cell: 0.5,
            radius: 0.3,
            height: 1.,
            step: 0.3,
            slope_degrees: 45.,
            mask: u32::MAX,
        }
    }
}

impl Bake {
    pub(crate) fn dimensions(self) -> Result<[u16; 2], String> {
        let delta = Vec3::from_array(self.max) - Vec3::from_array(self.min);
        if !self
            .min
            .into_iter()
            .chain(self.max)
            .all(|v| v.is_finite() && v.abs() <= 100_000.)
            || !delta.cmpgt(Vec3::ZERO).all()
            || !(0.1..=10.).contains(&self.cell)
            || !(0.05..=10.).contains(&self.radius)
            || !(self.radius * 2. ..=20.).contains(&self.height)
            || !(0.01..=5.).contains(&self.step)
            || !(0. ..=65.).contains(&self.slope_degrees)
        {
            return Err("Invalid navigation bounds or agent dimensions.".into());
        }
        let width = (delta.x / self.cell).floor() as usize;
        let depth = (delta.z / self.cell).floor() as usize;
        if width == 0
            || depth == 0
            || width
                .checked_mul(depth)
                .is_none_or(|count| count > MAX_CELLS)
        {
            return Err(
                "Navigation bake needs between 1 and 32768 cells. Adjust bounds or cell size."
                    .into(),
            );
        }
        Ok([width as u16, depth as u16])
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mesh {
    /// Bidirectional transfer pads (world-space floor coordinates).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<[[f32; 3]; 2]>,
    pub bake: Bake,
    pub(crate) heights: std::sync::Arc<[Option<f32>]>,
}

impl Mesh {
    pub fn bake(scene: &Scene, settings: Bake) -> Result<Self, String> {
        if scene.canvas2d.is_some() {
            return Err("Navigation mesh baking is available on 3D scenes.".into());
        }
        let mut scene = scene.clone();
        scene.assign_ids()?;
        scene.validate_objects()?;
        let dimensions = settings.dimensions()?;
        for object in &mut scene.objects {
            if object.body.as_ref().is_some_and(|b| b.nav_blocker) {
                object.body = None;
            }
        }
        let world =
            crate::physics::Physics::new(&scene)?.ok_or("Add static colliders before baking.")?;
        let heights = world.sample_navigation(settings, dimensions);
        if heights.iter().all(Option::is_none) {
            return Err("No walkable surface found in the bake bounds.".into());
        }
        Ok(Self {
            links: vec![],
            bake: settings,
            heights: heights.into(),
        })
    }

    pub(crate) fn validate(&self) -> Result<(), String> {
        let [width, depth] = self.bake.dimensions()?;
        if self.heights.is_empty()
            || self.heights.len() > usize::from(width) * usize::from(depth) * 64
            || !self
                .heights
                .len()
                .is_multiple_of(usize::from(width) * usize::from(depth))
            || self.links.len() > 128
            || self
                .links
                .iter()
                .flatten()
                .flatten()
                .any(|v| !v.is_finite() || v.abs() > 100000.)
            || self
                .heights
                .iter()
                .flatten()
                .any(|y| !(self.bake.min[1]..=self.bake.max[1]).contains(y))
        {
            return Err("Invalid baked navigation mesh.".into());
        }
        Ok(())
    }

    pub fn walkable_cells(&self) -> usize {
        self.heights.iter().flatten().count()
    }

    fn center(&self, index: usize, width: usize, height: f32) -> Vec3 {
        let [x, _, z] = self.bake.min;
        vec3(
            x + (index % width) as f32 * self.bake.cell + self.bake.cell * 0.5,
            height,
            z + ((index / width)
                % ((self.bake.max[2] - self.bake.min[2]) / self.bake.cell).floor() as usize)
                as f32
                * self.bake.cell
                + self.bake.cell * 0.5,
        )
    }

    /// Route through adjacent cells on the baked surface. Waypoints are in world coordinates.
    pub fn route(&self, from: [f32; 3], to: [f32; 3]) -> Option<Vec<[f32; 3]>> {
        self.plan(from, to, &BTreeSet::new())
            .map(|r| r.into_iter().map(|w| w.0).collect())
    }

    fn plan(
        &self,
        from: [f32; 3],
        to: [f32; 3],
        blocked: &BTreeSet<usize>,
    ) -> Option<Vec<([f32; 3], bool)>> {
        let [width, depth] = self.bake.dimensions().ok()?.map(usize::from);
        let stride = width * depth;
        let nearest = |point: [f32; 3], avoid_blocked: bool| {
            self.heights
                .iter()
                .enumerate()
                .filter_map(|(i, &y)| {
                    let delta = self.center(i, width, y?) - Vec3::from_array(point);
                    let horizontal = delta.x.hypot(delta.z);
                    (horizontal <= 2. * self.bake.cell
                        && delta.y.abs() <= self.bake.height + self.bake.step
                        && (!avoid_blocked || !blocked.contains(&i)))
                    .then_some((horizontal + delta.y.abs() * 0.5, i))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, i)| i)
        };
        let start = nearest(from, true)?;
        let goal = nearest(to, false)?;
        if blocked.contains(&goal) {
            return None;
        }
        let mut links = Vec::new();
        for [a, b] in &self.links {
            if let (Some(a), Some(b)) = (nearest(*a, false), nearest(*b, false)) {
                if blocked.contains(&a) || blocked.contains(&b) {
                    continue;
                }
                links.push((a, b));
                links.push((b, a));
            }
        }
        let heuristic = |i: usize| {
            if links.is_empty() {
                (i % width).abs_diff(goal % width)
                    + (i % stride / width).abs_diff(goal % stride / width)
            } else {
                0
            }
        };
        let mut pending =
            BinaryHeap::from([(Reverse(heuristic(start)), Reverse(0), Reverse(start))]);
        let mut transfer = vec![false; self.heights.len()];
        let mut previous = vec![usize::MAX; self.heights.len()];
        let mut costs = vec![usize::MAX; self.heights.len()];
        costs[start] = 0;
        while let Some((_, Reverse(cost), Reverse(index))) = pending.pop() {
            if cost != costs[index] {
                continue;
            }
            if index == goal {
                let mut route = vec![(
                    self.center(goal, width, self.heights[goal]?).to_array(),
                    transfer[goal],
                )];
                let mut i = goal;
                while i != start {
                    i = previous[i];
                    route.push((
                        self.center(i, width, self.heights[i]?).to_array(),
                        transfer[i],
                    ));
                }
                route.reverse();
                return Some(route);
            }
            let cell = index % stride;
            let col = cell % width;
            let row = cell / width;
            let height = self.heights[index]?;
            let neighbors = [
                (col > 0).then(|| cell - 1),
                (col + 1 < width).then_some(cell + 1),
                (row > 0).then(|| cell - width),
                (row + 1 < depth).then_some(cell + width),
            ];
            let walk = neighbors
                .into_iter()
                .flatten()
                .flat_map(|cell| (cell..self.heights.len()).step_by(stride))
                .filter(|&i| self.heights[i].is_some_and(|y| (y - height).abs() <= self.bake.step))
                .map(|i| (i, false));
            for (next, pad) in walk.chain(
                links
                    .iter()
                    .filter(|(a, _)| *a == index)
                    .map(|(_, b)| (*b, true)),
            ) {
                if cost + 1 < costs[next] && !blocked.contains(&next) {
                    transfer[next] = pad;
                    costs[next] = cost + 1;
                    previous[next] = index;
                    pending.push((
                        Reverse(cost + 1 + heuristic(next)),
                        Reverse(cost + 1),
                        Reverse(next),
                    ));
                }
            }
        }
        None
    }

    pub fn draw(&self, camera: &Camera3D) {
        let Ok([width, _]) = self.bake.dimensions() else {
            return;
        };
        let h = self.bake.cell * 0.5;
        set_camera(camera);
        let color = Color::from_rgba(64, 200, 242, 155);
        for (i, y) in self
            .heights
            .iter()
            .enumerate()
            .step_by(self.heights.len().div_ceil(4096).max(1))
        {
            let Some(y) = y else { continue };
            let p = self.center(i, usize::from(width), y + 0.045);
            let corners = [
                p + vec3(-h, 0., -h),
                p + vec3(h, 0., -h),
                p + vec3(h, 0., h),
                p + vec3(-h, 0., h),
            ];
            for edge in 0..4 {
                draw_line_3d(corners[edge], corners[(edge + 1) % 4], color);
            }
            draw_line_3d(corners[0], corners[2], color);
        }
        set_default_camera();
    }
}

#[derive(Default)]
pub(crate) struct Steering {
    routes: HashMap<u64, Route>,
    pub(crate) axes: HashMap<u64, Vec2>,
    blockers: Vec<(Vec3, Vec3)>,
    blocked: BTreeSet<usize>,
}
struct Route {
    goal: [f32; 3],
    points: Vec<([f32; 3], bool)>,
    next: usize,
}

impl Steering {
    pub fn update(&mut self, scene: &mut Scene, dt: f32) {
        self.axes.clear();
        let Some(mesh) = &scene.navigation else {
            self.axes.extend(
                scene
                    .objects
                    .iter()
                    .filter(|o| o.nav_agent.is_some())
                    .map(|o| (o.id, Vec2::ZERO)),
            );
            self.routes.clear();
            self.blockers.clear();
            self.blocked.clear();
            return;
        };
        let mut blockers = Vec::new();
        for o in &scene.objects {
            let Some(b) = o.body.as_ref().filter(|b| b.nav_blocker) else {
                continue;
            };
            let half = Vec3::from_array(o.scale).abs() * Vec3::from_array(b.size) * 0.5;
            let [x, y, z] = o.rotation.map(f32::to_radians);
            let rot = Mat3::from_quat(Quat::from_euler(EulerRot::XYZ, x, y, z));
            let bounds =
                rot.x_axis.abs() * half.x + rot.y_axis.abs() * half.y + rot.z_axis.abs() * half.z;
            blockers.push((Vec3::from_array(o.position), bounds));
        }
        let changed = blockers != self.blockers;
        if changed {
            self.blockers = blockers;
            self.blocked.clear();
            let width = mesh.bake.dimensions().unwrap()[0] as usize;
            for (i, y) in mesh.heights.iter().enumerate() {
                if let Some(y) = y {
                    let p = mesh.center(i, width, *y);
                    if self.blockers.iter().any(|(c, h)| {
                        (p.x - c.x).abs() < h.x + mesh.bake.radius
                            && (p.z - c.z).abs() < h.z + mesh.bake.radius
                            && p.y < c.y + h.y
                            && p.y + mesh.bake.height > c.y - h.y
                    }) {
                        self.blocked.insert(i);
                    }
                }
            }
        }
        let agents: Vec<_> = scene
            .objects
            .iter()
            .filter(|o| o.nav_agent.is_some())
            .map(|o| (o.id, Vec3::from_array(o.position)))
            .collect();
        for o in &mut scene.objects {
            let Some(agent) = o.nav_agent else { continue };
            let route = self.routes.entry(o.id).or_insert_with(|| Route {
                goal: [f32::INFINITY; 3],
                points: vec![],
                next: 0,
            });
            if changed || agent.goal != route.goal {
                route.goal = agent.goal;
                route.next = 0;
                route.points = mesh
                    .plan(o.position, agent.goal, &self.blocked)
                    .unwrap_or_default();
                // Look along straight corridors instead of steering back to each sampled cell while sidestepping.
                let mut corners = Vec::new();
                for i in 0..route.points.len() {
                    if i > 0
                        && i + 1 < route.points.len()
                        && !route.points[i].1
                        && !route.points[i + 1].1
                    {
                        let a = Vec3::from_array(route.points[i - 1].0);
                        let b = Vec3::from_array(route.points[i].0);
                        let c = Vec3::from_array(route.points[i + 1].0);
                        if (b - a).normalize_or_zero().dot((c - b).normalize_or_zero()) > 0.99999 {
                            continue;
                        }
                    }
                    corners.push(route.points[i]);
                }
                route.points = corners;
            }
            let mut movement = Vec2::ZERO;
            while let Some(&(p, pad)) = route.points.get(route.next) {
                if pad && route.next > 0 {
                    let clearance = o.position[1] - route.points[route.next - 1].0[1];
                    o.position = [p[0], p[1] + clearance, p[2]];
                }
                let delta = vec2(p[0] - o.position[0], p[2] - o.position[2]);
                if delta.length() <= 0.045 {
                    route.next += 1;
                    continue;
                }
                movement = (delta / (dt * o.speed).max(0.001)).clamp_length_max(1.);
                let mut correction = Vec2::ZERO;
                for &(id, pos) in &agents {
                    if id == o.id || (pos.y - o.position[1]).abs() > mesh.bake.height {
                        continue;
                    }
                    let other = vec2(pos.x - o.position[0], pos.z - o.position[2]);
                    let distance = other.length();
                    let reach = mesh.bake.radius * 4.;
                    if distance > 0.0001 && distance < reach {
                        let toward = other / distance;
                        let closing = movement.dot(toward);
                        if closing > 0. {
                            let blend = (1. - distance / reach).clamp(0., 1.);
                            correction += vec2(-toward.y, toward.x) * blend * 2.;
                            let clearance = (distance - 2. * mesh.bake.radius).max(0.);
                            let allowed = clearance / (2. * dt * o.speed).max(0.001);
                            correction -= toward * (closing - allowed).max(0.);
                        }
                    }
                }
                movement = (movement + correction).clamp_length_max(1.);
                break;
            }
            self.axes.insert(o.id, movement);
        }
        self.routes.retain(|id, _| self.axes.contains_key(id));
    }
}
