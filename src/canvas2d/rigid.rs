//! Optional rigid-body simulation in canvas units, with Y pointing down.
use super::{Body, BodyKind, Material};
use crate::{
    controls::GameActions,
    physics::{Event, EventKind},
    runtime::{Object, Scene},
};
use rapier2d::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn advanced(b: &Body) -> bool {
    b.kind == BodyKind::Dynamic
        || !b.polygon.is_empty()
        || b.material != Material::default()
        || b.hinge.is_some()
}

pub(super) fn valid_body(b: &Body) -> bool {
    let m = &b.material;
    if !(0. ..=4.).contains(&m.friction)
        || !(0. ..=1.).contains(&m.restitution)
        || !(0.01..=1000.).contains(&m.density)
        || b.velocity.iter().any(|v| !(-100. ..=100.).contains(v))
        || b.hinge.is_some_and(|p| {
            b.kind != BodyKind::Dynamic || p.iter().any(|v| v.abs() > 100_000. || !v.is_finite())
        })
    {
        return false;
    }
    if b.polygon.is_empty() {
        return true;
    }
    if !(3..=16).contains(&b.polygon.len())
        || b.polygon
            .iter()
            .flatten()
            .any(|v| !(-32. ..=32.).contains(v))
    {
        return false;
    }
    let points: Vec<_> = b.polygon.iter().map(|p| Point::from(*p)).collect();
    // Require every vertex to be on the same side of each boundary edge.
    let winding = (points[1] - points[0])
        .perp(&(points[2] - points[0]))
        .signum();
    (0..points.len()).all(|i| {
        let j = (i + 1) % points.len();
        points.iter().enumerate().all(|(k, p)| {
            k == i || k == j || (points[j] - points[i]).perp(&(p - points[i])) * winding > 0.00001
        })
    })
}

fn shape(b: &Body) -> SharedShape {
    if !b.polygon.is_empty() {
        let points: Vec<_> = b.polygon.iter().map(|p| Point::from(*p)).collect();
        if let Some(s) = SharedShape::convex_hull(&points) {
            return s;
        }
    }
    SharedShape::cuboid(b.size[0] * 0.5, b.size[1] * 0.5)
}
fn pose(o: &Object) -> Isometry<Real> {
    Isometry::new(
        vector![o.position[0], o.position[1]],
        o.rotation[2].to_radians(),
    )
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RayHit {
    pub distance: f32,
    pub point: [f32; 2],
    pub object: Option<u64>,
    pub tile: Option<[i32; 2]>,
}

/// Cast against solid tiles and non-sensor bodies. Direction need not be normalized.
pub fn raycast(
    scene: &Scene,
    origin: [f32; 2],
    direction: [f32; 2],
    limit: f32,
    ignore: Option<u64>,
) -> Option<RayHit> {
    Queries::new(scene).cast(scene.canvas2d.as_ref()?, origin, direction, limit, ignore)
}

pub(super) struct Queries(Vec<(u64, Isometry<Real>, SharedShape)>);
impl Queries {
    pub fn new(scene: &Scene) -> Self {
        Self(
            scene
                .objects
                .iter()
                .filter_map(|o| {
                    let b = o.body2d.as_ref().filter(|b| b.kind != BodyKind::Sensor)?;
                    Some((o.id, pose(o), shape(b)))
                })
                .collect(),
        )
    }

    pub fn cast(
        &self,
        canvas: &super::Canvas,
        origin: [f32; 2],
        direction: [f32; 2],
        limit: f32,
        ignore: Option<u64>,
    ) -> Option<RayHit> {
        if !(0. ..=100_000.).contains(&limit)
            || origin.iter().chain(&direction).any(|n| !n.is_finite())
        {
            return None;
        }
        let dir = Vector::from(direction).try_normalize(1e-8)?;
        let ray = Ray::new(Point::from(origin), dir);
        let mut best = None;
        let mut distance = limit;
        for (id, pose, shape) in &self.0 {
            if Some(*id) == ignore {
                continue;
            }
            if let Some(t) = shape.cast_ray(pose, &ray, distance, true) {
                distance = t;
                best = Some(RayHit {
                    distance: t,
                    point: ray.point_at(t).coords.into(),
                    object: Some(*id),
                    tile: None,
                });
            }
        }
        // Clip the ray to the map before walking cells, including rays starting outside it.
        let bounds = SharedShape::cuboid(
            f32::from(canvas.width) * 0.5,
            f32::from(canvas.height) * 0.5,
        );
        let center = Isometry::translation(
            f32::from(canvas.width) * 0.5,
            f32::from(canvas.height) * 0.5,
        );
        let Some(mut t) = bounds.cast_ray(&center, &ray, distance, true) else {
            return best;
        };
        let p = ray.point_at(t);
        let cell_index = |x: f32, d: f32| {
            if d < 0. && x == x.floor() {
                x as i32 - 1
            } else {
                x.floor() as i32
            }
        };
        let mut cell = [cell_index(p.x, dir.x), cell_index(p.y, dir.y)];
        let step = [dir.x.signum() as i32, dir.y.signum() as i32];
        let mut edge = [f32::INFINITY; 2];
        for a in 0..2 {
            if dir[a] != 0. {
                edge[a] = ((cell[a] + i32::from(dir[a] > 0.)) as f32 - origin[a]) / dir[a];
            }
        }
        for _ in 0..usize::from(canvas.width) + usize::from(canvas.height) + 2 {
            if t > distance {
                break;
            }
            if canvas.solid(cell[0], cell[1]) {
                return Some(RayHit {
                    distance: t,
                    point: ray.point_at(t).coords.into(),
                    object: None,
                    tile: Some(cell),
                });
            }
            let next = edge[0].min(edge[1]);
            for a in 0..2 {
                if edge[a] == next {
                    cell[a] += step[a];
                    edge[a] += 1. / dir[a].abs();
                }
            }
            t = next;
            if canvas.index(cell[0], cell[1]).is_none() {
                break;
            }
        }
        best
    }
}

pub fn objects_at(scene: &Scene, position: [f32; 2]) -> Vec<u64> {
    scene
        .objects
        .iter()
        .filter(|o| {
            o.body2d
                .as_ref()
                .is_some_and(|b| shape(b).contains_point(&pose(o), &Point::from(position)))
        })
        .map(|o| o.id)
        .collect()
}

pub(super) struct Solver {
    pipeline: PhysicsPipeline,
    islands: IslandManager,
    broad: BroadPhaseMultiSap,
    narrow: NarrowPhase,
    bodies: RigidBodySet,
    colliders: ColliderSet,
    joints: ImpulseJointSet,
    multi: MultibodyJointSet,
    ccd: CCDSolver,
    anchor: RigidBodyHandle,
    entries: BTreeMap<u64, (RigidBodyHandle, ColliderHandle)>,
    contacts: BTreeSet<(u64, u64, bool)>,
}
impl Solver {
    pub fn new(scene: &Scene) -> Self {
        let mut bodies = RigidBodySet::new();
        let anchor = bodies.insert(RigidBodyBuilder::fixed());
        let mut colliders = ColliderSet::new();
        let canvas = scene.canvas2d.as_ref().unwrap();
        // One collider per continuous run avoids internal seams on flat floors.
        for y in 0..i32::from(canvas.height) {
            let mut x = 0;
            while x < i32::from(canvas.width) {
                if !canvas.solid(x, y) {
                    x += 1;
                    continue;
                }
                let start = x;
                while canvas.solid(x, y) {
                    x += 1;
                }
                colliders.insert(
                    ColliderBuilder::cuboid((x - start) as f32 * 0.5, 0.5)
                        .translation(vector![(x + start) as f32 * 0.5, y as f32 + 0.5]),
                );
            }
        }
        Self {
            pipeline: PhysicsPipeline::new(),
            islands: Default::default(),
            broad: Default::default(),
            narrow: Default::default(),
            bodies,
            colliders,
            joints: Default::default(),
            multi: Default::default(),
            ccd: Default::default(),
            anchor,
            entries: Default::default(),
            contacts: Default::default(),
        }
    }

    pub fn step(&mut self, scene: &mut Scene, actions: GameActions, dt: f32) -> Vec<Event> {
        self.entries.retain(|id, (h, _)| {
            if scene
                .objects
                .iter()
                .any(|o| o.id == *id && o.body2d.is_some())
            {
                return true;
            }
            self.bodies.remove(
                *h,
                &mut self.islands,
                &mut self.colliders,
                &mut self.joints,
                &mut self.multi,
                true,
            );
            false
        });
        for o in &scene.objects {
            let Some(b) = &o.body2d else { continue };
            let (h, c) = *self.entries.entry(o.id).or_insert_with(|| {
                let mut rb = match b.kind {
                    BodyKind::Character => RigidBodyBuilder::dynamic().lock_rotations(),
                    BodyKind::Dynamic => RigidBodyBuilder::dynamic(),
                    _ => RigidBodyBuilder::fixed(),
                };
                rb = rb
                    .position(pose(o))
                    .linvel(Vector::from(b.velocity))
                    .ccd_enabled(true);
                let h = self.bodies.insert(rb);
                let c = self.colliders.insert_with_parent(
                    ColliderBuilder::new(shape(b))
                        .sensor(b.kind == BodyKind::Sensor)
                        .density(b.material.density)
                        .friction(b.material.friction)
                        .restitution(b.material.restitution)
                        .user_data(u128::from(o.id)),
                    h,
                    &mut self.bodies,
                );
                if let Some(p) = b.hinge {
                    let pivot = Point::from(p);
                    self.joints.insert(
                        self.anchor,
                        h,
                        RevoluteJointBuilder::new()
                            .local_anchor1(pivot)
                            .local_anchor2(pose(o).inverse_transform_point(&pivot)),
                        true,
                    );
                }
                (h, c)
            });
            let expected = pose(o);
            let current = self.bodies[h].position();
            if (expected.translation.vector - current.translation.vector).norm_squared() > 1e-10
                || expected.rotation.angle_to(&current.rotation).abs() > 1e-5
            {
                self.bodies[h].set_position(expected, true);
            }
            if b.kind == BodyKind::Character {
                let grounded = self.narrow.contact_pairs_with(c).any(|pair| {
                    pair.has_any_active_contact
                        && pair.manifolds.iter().any(|m| {
                            let sign = if pair.collider1 == c { 1. } else { -1. };
                            m.data.normal.y * sign > 0.5
                        })
                });
                let mut v = *self.bodies[h].linvel();
                v.x = actions.movement.x * o.speed;
                if grounded && actions.jump {
                    v.y = -b.jump_speed;
                }
                self.bodies[h].set_linvel(v, true);
            }
        }
        let gravity = scene.canvas2d.as_ref().unwrap().gravity;
        self.pipeline.step(
            &vector![0., gravity],
            &IntegrationParameters {
                dt,
                ..Default::default()
            },
            &mut self.islands,
            &mut self.broad,
            &mut self.narrow,
            &mut self.bodies,
            &mut self.colliders,
            &mut self.joints,
            &mut self.multi,
            &mut self.ccd,
            None,
            &(),
            &(),
        );
        for o in &mut scene.objects {
            if let Some((h, _)) = self.entries.get(&o.id) {
                let rb = &self.bodies[*h];
                if rb.is_dynamic() {
                    o.position[0] = rb.translation().x;
                    o.position[1] = rb.translation().y;
                    o.rotation[2] = rb.rotation().angle().to_degrees();
                }
            }
        }
        let mut contacts = BTreeSet::new();
        let mut add = |c1: ColliderHandle, c2: ColliderHandle, sensor| {
            let a = self.colliders[c1].user_data as u64;
            let b = self.colliders[c2].user_data as u64;
            if a != 0 && b != 0 {
                contacts.insert((a.min(b), a.max(b), sensor));
            }
        };
        for (c1, c2, hit) in self.narrow.intersection_pairs() {
            if hit {
                add(c1, c2, true);
            }
        }
        for p in self.narrow.contact_pairs() {
            if p.has_any_active_contact {
                add(p.collider1, p.collider2, false);
            }
        }
        let mut events = Vec::new();
        for (pairs, enter) in [
            (contacts.difference(&self.contacts), true),
            (self.contacts.difference(&contacts), false),
        ] {
            for &(a, b, sensor) in pairs.take(4096 - events.len()) {
                events.push(Event {
                    a,
                    b,
                    kind: match (sensor, enter) {
                        (true, true) => EventKind::TriggerEnter,
                        (true, false) => EventKind::TriggerExit,
                        (false, true) => EventKind::CollisionEnter,
                        _ => EventKind::CollisionExit,
                    },
                });
            }
        }
        self.contacts = contacts;
        events
    }
}
