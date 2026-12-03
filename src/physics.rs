use crate::runtime::{Object, Scene, Shape as RenderShape};
use macroquad::prelude::{EulerRot, Mat4, Quat, Vec2, Vec3};
use rapier3d::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const STEP: f32 = 1. / 60.;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BodyKind {
    Static,
    Dynamic,
    Kinematic,
    Character,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColliderKind {
    Box,
    Sphere,
    Capsule,
    Compound,
    Mesh,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ColliderPart {
    pub collider: ColliderKind,
    pub size: [f32; 3],
    pub offset: [f32; 3],
    pub rotation: [f32; 3],
}

impl Default for ColliderPart {
    fn default() -> Self {
        Self {
            collider: ColliderKind::Box,
            size: [1.; 3],
            offset: [0.; 3],
            rotation: [0.; 3],
        }
    }
}

fn all_layers() -> u32 {
    u32::MAX
}
fn is_all_layers(value: &u32) -> bool {
    *value == all_layers()
}
fn is_layer_zero(value: &u8) -> bool {
    *value == 0
}
fn valid_size(size: [f32; 3]) -> bool {
    size.into_iter()
        .all(|value| (0.001..=10_000.).contains(&value))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JointKind {
    Hinge,
    Slider,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Joint {
    pub kind: JointKind,
    /// World-space anchor and axis at spawn.
    pub anchor: [f32; 3],
    pub axis: [f32; 3],
    /// Degrees for a hinge, scene units for a slider.
    pub limits: [f32; 2],
}

#[derive(Clone, Copy, Debug)]
pub enum SweepShape {
    Sphere(f32),
    Box([f32; 3]),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Body {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub joint: Option<Joint>,
    pub ccd: bool,
    pub initial_velocity: [f32; 3],
    /// Excluded during bake and carved out of routes at its live position.
    pub nav_blocker: bool,
    pub kind: BodyKind,
    pub collider: ColliderKind,
    /// Full box dimensions, or the sphere's diameter in the X field.
    pub size: [f32; 3],
    pub sensor: bool,
    #[serde(skip_serializing_if = "is_layer_zero")]
    pub layer: u8,
    #[serde(skip_serializing_if = "is_all_layers")]
    pub mask: u32,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<ColliderPart>,
    pub gravity_scale: f32,
    pub friction: f32,
    pub restitution: f32,
    pub lock_rotation: bool,
    pub max_slope_degrees: f32,
    pub jump_height: f32,
}

impl Default for Body {
    fn default() -> Self {
        Self {
            joint: None,
            ccd: true,
            initial_velocity: [0.; 3],
            nav_blocker: false,
            kind: BodyKind::Static,
            collider: ColliderKind::Box,
            size: [1.; 3],
            sensor: false,
            layer: 0,
            mask: all_layers(),
            parts: Vec::new(),
            gravity_scale: 1.,
            friction: 0.5,
            restitution: 0.,
            lock_rotation: false,
            max_slope_degrees: 45.,
            jump_height: 1.0,
        }
    }
}

impl Body {
    pub fn character() -> Self {
        Self {
            kind: BodyKind::Character,
            collider: ColliderKind::Capsule,
            size: [0.6, 1., 0.6],
            ..Self::default()
        }
    }

    fn groups(&self) -> InteractionGroups {
        InteractionGroups::new(
            Group::from_bits_retain(1_u32 << self.layer),
            Group::from_bits_retain(self.mask),
        )
    }

    pub fn validate(&self) -> Result<(), &'static str> {
        if self.nav_blocker && self.collider != ColliderKind::Box {
            return Err("Navigation blockers use box colliders.");
        }
        if self
            .initial_velocity
            .iter()
            .any(|v| !(-10000. ..=10000.).contains(v))
        {
            return Err("Invalid initial velocity.");
        }
        if let Some(j) = self.joint {
            if self.kind != BodyKind::Dynamic
                || !j
                    .anchor
                    .iter()
                    .chain(&j.axis)
                    .chain(&j.limits)
                    .all(|v| v.abs() <= 100000.)
                || Vec3::from_array(j.axis).length_squared() < 0.00001
                || j.limits[0] > j.limits[1]
            {
                return Err(
                    "A world joint requires a dynamic body, a finite axis and ordered limits.",
                );
            }
        }
        if !valid_size(self.size) || self.layer >= 32 {
            return Err("Use positive collider dimensions and a collision layer from 0 to 31.");
        }
        if self.collider == ColliderKind::Mesh && self.kind != BodyKind::Static {
            return Err("Mesh colliders require a static body.");
        }
        if self.parts.len() > 32
            || (self.collider == ColliderKind::Compound && self.parts.is_empty())
            || self.parts.iter().any(|p| {
                !matches!(
                    p.collider,
                    ColliderKind::Box | ColliderKind::Sphere | ColliderKind::Capsule
                ) || !valid_size(p.size)
                    || !p.offset.into_iter().chain(p.rotation).all(f32::is_finite)
            })
        {
            return Err("A compound collider needs 1–32 valid primitive parts.");
        }
        if self.kind == BodyKind::Character
            && (self.collider != ColliderKind::Capsule || self.sensor || self.gravity_scale < 0.)
        {
            return Err("Character bodies require a solid capsule and nonnegative gravity scale.");
        }
        if !(0. ..=89.).contains(&self.max_slope_degrees)
            || !(0. ..=100.).contains(&self.jump_height)
        {
            return Err("Use a slope angle of 0..89 degrees and jump height of 0..100.");
        }
        if !(-10. ..=10.).contains(&self.gravity_scale) {
            return Err("Gravity scale must be between -10 and 10.");
        }
        if !(0. ..=2.).contains(&self.friction) || !(0. ..=1.).contains(&self.restitution) {
            return Err("Friction must be in 0..2 and restitution in 0..1.");
        }
        Ok(())
    }
}

pub fn default_gravity() -> [f32; 3] {
    [0., -9.81, 0.]
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    CollisionEnter,
    CollisionExit,
    TriggerEnter,
    TriggerExit,
}

impl EventKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CollisionEnter => "collision_enter",
            Self::CollisionExit => "collision_exit",
            Self::TriggerEnter => "trigger_enter",
            Self::TriggerExit => "trigger_exit",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub kind: EventKind,
    pub a: u64,
    pub b: u64,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct RayHit {
    pub object_id: u64,
    pub point: [f32; 3],
    pub normal: [f32; 3],
    pub distance: f32,
}

pub(crate) type World = std::rc::Rc<std::cell::RefCell<Option<Physics>>>;

pub(crate) struct Physics {
    queries: QueryPipeline,
    pipeline: PhysicsPipeline,
    islands: IslandManager,
    broad: BroadPhaseMultiSap,
    narrow: NarrowPhase,
    bodies: RigidBodySet,
    colliders: ColliderSet,
    impulses: ImpulseJointSet,
    multibodies: MultibodyJointSet,
    ccd: CCDSolver,
    anchor: RigidBodyHandle,
    entries: Vec<Entry>,
    contacts: BTreeSet<(u64, u64, bool)>,
}

struct Entry {
    index: usize,
    body: RigidBodyHandle,
    collider: ColliderHandle,
    pose: Pose,
    mesh_local: Option<Mat4>,
    vertical_speed: f32,
    grounded: bool,
    moved_on_ground: bool,
}

#[derive(Clone, Copy)]
struct Pose {
    center: Vec3,
    rotation: Quat,
    scale: Vec3,
}

impl Pose {
    fn isometry(self) -> Isometry<Real> {
        use rapier3d::na::{Quaternion, Translation3, UnitQuaternion};
        let [x, y, z, w] = self.rotation.to_array();
        Isometry::from_parts(
            Translation3::from(self.center.to_array()),
            UnitQuaternion::new_normalize(Quaternion::new(w, x, y, z)),
        )
    }

    fn valid(self) -> bool {
        self.center.is_finite() && self.rotation.is_finite() && self.scale.is_finite()
    }
}

fn poses(scene: &Scene) -> Vec<Pose> {
    let mut matrices = vec![(Mat4::IDENTITY, Quat::IDENTITY); scene.objects.len()];
    let mut poses = vec![
        Pose {
            center: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE
        };
        scene.objects.len()
    ];
    for (index, _, parent) in scene.object_order() {
        let object = &scene.objects[index];
        let (matrix, rotation) =
            parent.map_or((Mat4::IDENTITY, Quat::IDENTITY), |parent| matrices[parent]);
        let [x, y, z] = object.rotation.map(f32::to_radians);
        let rotation = (rotation * Quat::from_euler(EulerRot::XYZ, x, y, z)).normalize();
        let matrix = matrix * object.matrix();
        matrices[index] = (matrix, rotation);
        poses[index] = Pose {
            center: matrix.transform_point3(Vec3::ZERO),
            rotation,
            scale: Vec3::new(
                matrix.x_axis.truncate().length(),
                matrix.y_axis.truncate().length(),
                matrix.z_axis.truncate().length(),
            ),
        };
    }
    poses
}

fn capsule(size: [f32; 3], scale: Vec3) -> (f32, f32) {
    let radius = (0.5 * size[0] * scale.x.max(scale.z)).clamp(0.0005, 10_000.);
    let half_segment = (0.5 * size[1] * scale.y - radius).clamp(0., 10_000.);
    (half_segment, radius)
}

fn primitive(kind: ColliderKind, dimensions: [f32; 3], scale: Vec3) -> SharedShape {
    let size = Vec3::from_array(dimensions) * scale;
    match kind {
        ColliderKind::Box => {
            let half = (size * 0.5).clamp(Vec3::splat(0.0005), Vec3::splat(10_000.));
            SharedShape::cuboid(half.x, half.y, half.z)
        }
        ColliderKind::Capsule => {
            let (half, radius) = capsule(dimensions, scale);
            SharedShape::capsule_y(half, radius)
        }
        ColliderKind::Sphere => {
            let radius = (dimensions[0] * scale.max_element() * 0.5).clamp(0.0005, 10_000.);
            SharedShape::ball(radius)
        }
        _ => unreachable!("compound and mesh shapes are built separately"),
    }
}

fn part_pose(part: &ColliderPart, scale: Vec3) -> Pose {
    let [x, y, z] = part.rotation.map(f32::to_radians);
    Pose {
        center: Vec3::from_array(part.offset) * scale,
        rotation: Quat::from_euler(EulerRot::XYZ, x, y, z),
        scale,
    }
}

pub(crate) fn mesh_model<'a>(
    scene: &'a Scene,
    object: &Object,
) -> Result<&'a crate::runtime::Model, String> {
    let model = match object.shape {
        RenderShape::Model(index) => scene.models.get(index),
        _ => None,
    };
    model
        .filter(|model| {
            model.rig.is_none() && model.parts.iter().any(|part| part.indices.len() >= 3)
        })
        .ok_or_else(|| {
            format!(
                "{}: a mesh collider needs a static imported model.",
                object.name
            )
        })
}

fn mesh_shape(scene: &Scene, object: &Object, local: Mat4) -> Result<SharedShape, String> {
    let model = mesh_model(scene, object)?;
    let mut vertices = Vec::new();
    let mut triangles = Vec::new();
    for part in model.parts.iter() {
        let start = u32::try_from(vertices.len()).map_err(|_| "Collider mesh is too large.")?;
        if vertices.len().saturating_add(part.vertices.len()) > 1_000_000 {
            return Err(format!(
                "{}: collider mesh exceeds one million vertices.",
                object.name
            ));
        }
        for vertex in &part.vertices {
            let point = local.transform_point3(Vec3::from_array(vertex.position));
            if !point.is_finite() {
                return Err(format!("{}: invalid mesh collider vertex.", object.name));
            }
            vertices.push(point.to_array().into());
        }
        let (part_triangles, remainder) = part.indices.as_chunks::<3>();
        if !remainder.is_empty() {
            return Err(format!(
                "{}: expected triangles in the collider mesh.",
                object.name
            ));
        }
        for triangle in part_triangles {
            if triangle
                .iter()
                .any(|&index| index as usize >= part.vertices.len())
            {
                return Err(format!("{}: invalid mesh collider index.", object.name));
            }
            if triangles.len() == 1_000_000 {
                return Err(format!(
                    "{}: collider mesh exceeds one million triangles.",
                    object.name
                ));
            }
            triangles.push([
                start + triangle[0],
                start + triangle[1],
                start + triangle[2],
            ]);
        }
    }
    SharedShape::trimesh(vertices, triangles).map_err(|error| format!("{}: {error}", object.name))
}

fn collider_shape(
    scene: &Scene,
    object: &Object,
    config: &Body,
    pose: Pose,
    local: Mat4,
) -> Result<SharedShape, String> {
    match config.collider {
        ColliderKind::Compound => Ok(SharedShape::compound(
            config
                .parts
                .iter()
                .map(|part| {
                    (
                        part_pose(part, pose.scale).isometry(),
                        primitive(part.collider, part.size, pose.scale),
                    )
                })
                .collect(),
        )),
        ColliderKind::Mesh => mesh_shape(scene, object, local),
        kind => Ok(primitive(kind, config.size, pose.scale)),
    }
}

fn mesh_local(pose: Pose, world: Mat4) -> Mat4 {
    Mat4::from_rotation_translation(pose.rotation, pose.center).inverse() * world
}

impl Physics {
    pub(crate) fn new(scene: &Scene) -> Result<Option<Self>, String> {
        if !scene.objects.iter().any(|object| object.body.is_some()) {
            return Ok(None);
        }
        let mut bodies = RigidBodySet::new();
        let anchor = bodies.insert(RigidBodyBuilder::fixed());
        let mut world = Self {
            queries: QueryPipeline::new(),
            pipeline: PhysicsPipeline::new(),
            islands: IslandManager::new(),
            broad: BroadPhaseMultiSap::new(),
            narrow: NarrowPhase::new(),
            bodies,
            anchor,
            colliders: ColliderSet::new(),
            impulses: ImpulseJointSet::new(),
            multibodies: MultibodyJointSet::new(),
            ccd: CCDSolver::new(),
            entries: Vec::new(),
            contacts: BTreeSet::new(),
        };
        world.sync(scene)?;
        Ok(Some(world))
    }

    pub(crate) fn grounded(&self, index: usize) -> bool {
        self.entries
            .iter()
            .any(|entry| entry.index == index && entry.grounded)
    }

    pub(crate) fn sample_navigation(
        &self,
        settings: crate::navigation::Bake,
        [width, depth]: [u16; 2],
    ) -> Vec<Option<f32>> {
        let radius = settings.radius + settings.cell * 0.3;
        let half = (settings.height * 0.5 - radius).max(0.);
        let clearance = SharedShape::capsule_y(half, radius);
        let allowed = |_: ColliderHandle, collider: &Collider| {
            (collider.collision_groups().memberships.bits() & settings.mask) != 0
        };
        let filter = QueryFilter::only_fixed()
            .exclude_sensors()
            .predicate(&allowed);
        let mut columns = Vec::with_capacity(usize::from(width) * usize::from(depth));
        for z in 0..depth {
            for x in 0..width {
                let x = settings.min[0] + settings.cell * (f32::from(x) + 0.5);
                let z = settings.min[2] + settings.cell * (f32::from(z) + 0.5);
                let mut floors = Vec::new();
                // Recast below each surface, so a single compound or triangle mesh can contain multiple storeys.
                let mut top = settings.max[1];
                for _ in 0..64 {
                    let ray = Ray::new(point![x, top, z], -Vector::y());
                    if top <= settings.min[1] {
                        break;
                    }
                    let Some((_, hit)) = self.queries.cast_ray_and_get_normal(
                        &self.bodies,
                        &self.colliders,
                        &ray,
                        top - settings.min[1],
                        false,
                        filter,
                    ) else {
                        break;
                    };
                    let y = top - hit.time_of_impact;
                    if hit.normal.y >= settings.slope_degrees.to_radians().cos() {
                        let pose = Isometry::translation(x, y + half + radius + 0.06, z);
                        if self
                            .queries
                            .intersection_with_shape(
                                &self.bodies,
                                &self.colliders,
                                &pose,
                                clearance.as_ref(),
                                filter,
                            )
                            .is_none()
                        {
                            floors.push(y);
                        }
                    }
                    top = y - 0.005;
                }
                columns.push(floors);
            }
        }
        let layers = columns.iter().map(Vec::len).max().unwrap_or(0).max(1);
        (0..layers)
            .flat_map(|l| columns.iter().map(move |col| col.get(l).copied()))
            .collect()
    }

    pub(crate) fn moving_on_ground(&self, index: usize) -> bool {
        self.entries
            .iter()
            .any(|e| e.index == index && e.moved_on_ground)
    }

    pub(crate) fn sync(&mut self, scene: &Scene) -> Result<(), String> {
        let poses = poses(scene);
        let mut indices = std::collections::HashMap::new();
        for (index, object) in scene
            .objects
            .iter()
            .enumerate()
            .filter(|(_, o)| o.body.is_some())
        {
            if !poses[index].valid() {
                return Err(format!(
                    "Invalid world transform for collider on {}.",
                    object.name
                ));
            }
            indices.insert(object.id, index);
        }
        let matrices = scene
            .objects
            .iter()
            .any(|o| {
                o.body
                    .as_ref()
                    .is_some_and(|b| b.collider == ColliderKind::Mesh)
            })
            .then(|| scene.world_transforms());
        // Prepare fallible shapes before changing the existing world.
        let mut new_shapes = std::collections::HashMap::new();
        let existing: BTreeSet<_> = self
            .entries
            .iter()
            .map(|entry| self.bodies[entry.body].user_data as u64)
            .collect();
        for (&id, &index) in &indices {
            if existing.contains(&id) {
                continue;
            }
            let object = &scene.objects[index];
            let config = object.body.as_ref().unwrap();
            let pose = poses[index];
            let local = (config.collider == ColliderKind::Mesh)
                .then(|| mesh_local(pose, matrices.as_ref().unwrap()[index].0));
            let shape =
                collider_shape(scene, object, config, pose, local.unwrap_or(Mat4::IDENTITY))?;
            new_shapes.insert(id, (shape, local));
        }
        self.entries.retain_mut(|entry| {
            let id = self.bodies[entry.body].user_data as u64;
            if let Some(index) = indices.remove(&id) {
                entry.index = index;
                return true;
            }
            self.bodies.remove(
                entry.body,
                &mut self.islands,
                &mut self.colliders,
                &mut self.impulses,
                &mut self.multibodies,
                true,
            );
            false
        });
        for (index, pose) in poses.into_iter().enumerate() {
            let object = &scene.objects[index];
            let Some(body) = &object.body else { continue };
            if !indices.contains_key(&object.id) {
                continue;
            }
            let builder = match body.kind {
                BodyKind::Static => RigidBodyBuilder::fixed(),
                BodyKind::Dynamic => RigidBodyBuilder::dynamic()
                    .ccd_enabled(body.ccd)
                    .linvel(body.initial_velocity.into()),
                BodyKind::Kinematic | BodyKind::Character => {
                    RigidBodyBuilder::kinematic_position_based()
                }
            }
            .user_data(u128::from(object.id))
            .position(pose.isometry())
            .gravity_scale(body.gravity_scale);
            let builder = if body.lock_rotation {
                builder.lock_rotations()
            } else {
                builder
            };
            let rigid_body = self.bodies.insert(builder.build());
            if let Some(j) = body.joint {
                let axis = UnitVector::new_normalize(j.axis.into());
                let rot =
                    Rotation::rotation_between(&Vector::x(), axis.as_ref()).unwrap_or_else(|| {
                        Rotation::from_axis_angle(&Vector::y_axis(), std::f32::consts::PI)
                    });
                let global = Isometry::from_parts(j.anchor.into(), rot);
                let (locked, free, limits) = match j.kind {
                    JointKind::Hinge => (
                        JointAxesMask::LOCKED_REVOLUTE_AXES,
                        JointAxis::AngX,
                        j.limits.map(f32::to_radians),
                    ),
                    JointKind::Slider => (
                        JointAxesMask::LOCKED_PRISMATIC_AXES,
                        JointAxis::LinX,
                        j.limits,
                    ),
                };
                let constraint = GenericJointBuilder::new(locked)
                    .local_frame1(global)
                    .local_frame2(pose.isometry().inverse() * global)
                    .limits(free, limits);
                self.impulses
                    .insert(self.anchor, rigid_body, constraint, true);
            }
            let (shape, mesh_local) = new_shapes.remove(&object.id).unwrap();
            let collider = self.colliders.insert_with_parent(
                ColliderBuilder::new(shape)
                    .collision_groups(body.groups())
                    .sensor(body.sensor)
                    .active_collision_types(ActiveCollisionTypes::all())
                    .friction(body.friction)
                    .restitution(body.restitution)
                    .user_data(u128::from(object.id))
                    .build(),
                rigid_body,
                &mut self.bodies,
            );
            self.entries.push(Entry {
                index,
                body: rigid_body,
                collider,
                pose,
                mesh_local,
                vertical_speed: 0.,
                grounded: false,
                moved_on_ground: false,
            });
        }
        self.queries.update(&self.colliders);
        Ok(())
    }

    pub(crate) fn raycast(
        world: &World,
        origin: [f32; 3],
        direction: [f32; 3],
        distance: f32,
        ignore: Option<u64>,
    ) -> Result<Option<RayHit>, String> {
        let direction = Vec3::from_array(direction);
        let scale = direction.abs().max_element();
        if !origin.iter().all(|v| v.is_finite())
            || !direction.is_finite()
            || scale == 0.
            || !distance.is_finite()
            || distance <= 0.
        {
            return Err(
                "Ray needs a finite origin, nonzero direction and positive finite range.".into(),
            );
        }
        let world = world.borrow();
        let Some(world) = world.as_ref() else {
            return Ok(None);
        };
        let ray = Ray::new(
            origin.into(),
            ((direction / scale).normalize().to_array()).into(),
        );
        let id = |collider: &Collider| {
            world.bodies[collider.parent().expect("colliders have bodies")].user_data as u64
        };
        let accept = |_, collider: &Collider| Some(id(collider)) != ignore;
        let filter = QueryFilter::default().exclude_sensors().predicate(&accept);
        Ok(world
            .queries
            .cast_ray_and_get_normal(
                &world.bodies,
                &world.colliders,
                &ray,
                distance,
                true,
                filter,
            )
            .map(|(handle, hit)| RayHit {
                object_id: id(&world.colliders[handle]),
                distance: hit.time_of_impact,
                point: ray.point_at(hit.time_of_impact).coords.into(),
                normal: hit.normal.into(),
            }))
    }

    pub(crate) fn sweep(
        world: &World,
        shape: SweepShape,
        origin: [f32; 3],
        motion: [f32; 3],
        ignore: Option<u64>,
    ) -> Result<Option<RayHit>, String> {
        let delta = Vec3::from_array(motion);
        let distance = delta.length();
        if !distance.is_finite() || distance <= 0. || !origin.iter().all(|v| v.is_finite()) {
            return Err("Sweep needs a finite start and nonzero motion.".into());
        }
        let shape = match shape {
            SweepShape::Sphere(r) if (0.001..=10000.).contains(&r) => SharedShape::ball(r),
            SweepShape::Box(s) if valid_size(s) => {
                SharedShape::cuboid(s[0] / 2., s[1] / 2., s[2] / 2.)
            }
            _ => return Err("Invalid sweep shape dimensions.".into()),
        };
        let world = world.borrow();
        let Some(w) = world.as_ref() else {
            return Ok(None);
        };
        let accept = |_, c: &Collider| Some(c.user_data as u64) != ignore;
        let filter = QueryFilter::default().exclude_sensors().predicate(&accept);
        let hit = w.queries.cast_shape(
            &w.bodies,
            &w.colliders,
            &Isometry::translation(origin[0], origin[1], origin[2]),
            &(delta / distance).to_array().into(),
            shape.as_ref(),
            rapier3d::parry::query::ShapeCastOptions::with_max_time_of_impact(distance),
            filter,
        );
        Ok(hit.map(|(h, hit)| RayHit {
            object_id: w.colliders[h].user_data as u64,
            distance: hit.time_of_impact,
            point: hit.witness1.coords.into(),
            normal: (*hit.normal1).into(),
        }))
    }

    pub(crate) fn step(
        &mut self,
        scene: &mut Scene,
        input: Vec2,
        jump: bool,
        steering: &std::collections::HashMap<u64, Vec2>,
    ) -> Vec<Event> {
        let poses = poses(scene);
        let matrices = self
            .entries
            .iter()
            .any(|entry| entry.mesh_local.is_some())
            .then(|| scene.world_transforms());
        let mut refresh_queries = false;
        for entry in &mut self.entries {
            let object = &scene.objects[entry.index];
            let config = object
                .body
                .as_ref()
                .expect("body configuration is fixed during play");
            let mut pose = poses[entry.index];
            if !pose.valid() {
                continue;
            }
            let local = entry
                .mesh_local
                .map(|_| mesh_local(pose, matrices.as_ref().unwrap()[entry.index].0));
            let mesh_changed = local
                .zip(entry.mesh_local)
                .is_some_and(|(next, previous)| !next.abs_diff_eq(previous, 0.0001));
            if mesh_changed || (pose.scale - entry.pose.scale).abs().max_element() > 0.00001 {
                if let Ok(shape) =
                    collider_shape(scene, object, config, pose, local.unwrap_or(Mat4::IDENTITY))
                {
                    refresh_queries = true;
                    self.colliders[entry.collider].set_shape(shape);
                    entry.mesh_local = local;
                }
            } else {
                pose.scale = entry.pose.scale;
            }
            let body = &mut self.bodies[entry.body];
            let changed = pose.center != entry.pose.center
                || pose.rotation.dot(entry.pose.rotation).abs() < 0.9999999;
            match config.kind {
                BodyKind::Static if changed => {
                    body.set_position(pose.isometry(), true);
                    refresh_queries = true;
                }
                BodyKind::Kinematic => body.set_next_kinematic_position(pose.isometry()),
                BodyKind::Dynamic => {
                    if changed {
                        body.set_position(pose.isometry(), true);
                    }
                    if object.speed != 0. {
                        let target = input * object.speed;
                        let velocity = vector![target.x, body.linvel().y, target.y];
                        if velocity != *body.linvel() {
                            body.set_linvel(velocity, true);
                        }
                    }
                }
                _ => {}
            }
            entry.pose = pose;
        }
        let [x, y, z] = scene.gravity;
        if refresh_queries
            && self
                .entries
                .iter()
                .any(|e| scene.objects[e.index].is_character())
        {
            self.bodies
                .propagate_modified_body_positions_to_colliders(&mut self.colliders);
            self.queries.update(&self.colliders);
        }
        for entry in &mut self.entries {
            let object = &scene.objects[entry.index];
            if !object.is_character() {
                continue;
            }
            let config = object.body.as_ref().unwrap();
            let gravity = y.min(0.) * config.gravity_scale;
            let autonomous = steering.get(&object.id);
            if jump && autonomous.is_none() && entry.grounded {
                entry.vertical_speed = (-2. * gravity * config.jump_height).sqrt();
            }
            entry.vertical_speed += gravity * STEP;
            let axes = autonomous.copied().unwrap_or(input).clamp_length_max(1.) * object.speed;
            let angle = config.max_slope_degrees.to_radians();
            let controller = rapier3d::control::KinematicCharacterController {
                max_slope_climb_angle: angle,
                min_slope_slide_angle: angle,
                ..Default::default()
            };
            let origin = entry.pose.isometry();
            let motion = controller.move_shape(
                STEP,
                &self.bodies,
                &self.colliders,
                &self.queries,
                self.colliders[entry.collider].shape(),
                &origin,
                vector![axes.x, entry.vertical_speed, axes.y] * STEP,
                QueryFilter::default()
                    .exclude_rigid_body(entry.body)
                    .exclude_sensors()
                    .groups(config.groups()),
                |_| {},
            );
            entry.grounded = motion.grounded && entry.vertical_speed <= 0.;
            entry.moved_on_ground =
                entry.grounded && motion.translation.x.hypot(motion.translation.z) > 0.0001;
            if entry.grounded
                || (entry.vertical_speed > 0.
                    && motion.translation.y < entry.vertical_speed * STEP - 0.001)
            {
                entry.vertical_speed = 0.;
            }
            let mut destination = origin;
            destination.translation.vector += motion.translation;
            self.bodies[entry.body].set_next_kinematic_position(destination);
        }
        self.pipeline.step(
            &vector![x, y, z],
            &IntegrationParameters {
                dt: STEP,
                ..Default::default()
            },
            &mut self.islands,
            &mut self.broad,
            &mut self.narrow,
            &mut self.bodies,
            &mut self.colliders,
            &mut self.impulses,
            &mut self.multibodies,
            &mut self.ccd,
            Some(&mut self.queries),
            &(),
            &(),
        );
        for entry in &mut self.entries {
            let object = &mut scene.objects[entry.index];
            if !object.is_dynamic() && !object.is_character() {
                continue;
            }
            let body = &self.bodies[entry.body];
            let p = body.translation();
            let q = body.rotation().quaternion();
            let rotation = Quat::from_xyzw(q.i, q.j, q.k, q.w).normalize();
            let (x, y, z) = rotation.to_euler(EulerRot::XYZ);
            object.position = [p.x, p.y, p.z];
            object.rotation = [x, y, z].map(f32::to_degrees);
            entry.pose.center = Vec3::from_array(object.position);
            entry.pose.rotation = rotation;
        }
        self.events()
    }

    fn events(&mut self) -> Vec<Event> {
        let pair = |a: ColliderHandle, b: ColliderHandle, sensor| {
            let a = self.colliders[a].user_data as u64;
            let b = self.colliders[b].user_data as u64;
            (a.min(b), a.max(b), sensor)
        };
        let contacts: BTreeSet<_> = self
            .narrow
            .contact_pairs()
            .filter(|pair| pair.has_any_active_contact)
            .map(|contact| pair(contact.collider1, contact.collider2, false))
            .chain(
                self.narrow
                    .intersection_pairs()
                    .filter(|(_, _, intersection)| *intersection)
                    .map(|(a, b, _)| pair(a, b, true)),
            )
            .collect();
        let event = |&(a, b, sensor): &(u64, u64, bool), entered| Event {
            kind: match (sensor, entered) {
                (false, true) => EventKind::CollisionEnter,
                (false, false) => EventKind::CollisionExit,
                (true, true) => EventKind::TriggerEnter,
                (true, false) => EventKind::TriggerExit,
            },
            a,
            b,
        };
        let events = contacts
            .difference(&self.contacts)
            .map(|pair| event(pair, true))
            .chain(
                self.contacts
                    .difference(&contacts)
                    .map(|pair| event(pair, false)),
            )
            .collect();
        self.contacts = contacts;
        events
    }
}

pub fn draw_gizmos(scene: &Scene, camera: &macroquad::prelude::Camera3D) {
    use macroquad::prelude::*;
    set_camera(camera);
    let matrices = scene
        .objects
        .iter()
        .any(|o| {
            o.body
                .as_ref()
                .is_some_and(|b| b.collider == ColliderKind::Mesh)
        })
        .then(|| scene.world_transforms());
    for (index, pose) in poses(scene).into_iter().enumerate() {
        let Some(config) = &scene.objects[index].body else {
            continue;
        };
        if !pose.valid() {
            continue;
        }
        let color = if config.sensor {
            Color::from_rgba(255, 198, 93, 200)
        } else {
            Color::from_rgba(110, 228, 179, 200)
        };
        unsafe {
            get_internal_gl()
                .quad_gl
                .push_model_matrix(Mat4::from_rotation_translation(pose.rotation, pose.center));
        }
        match config.collider {
            ColliderKind::Compound => {
                for part in &config.parts {
                    let local = part_pose(part, pose.scale);
                    unsafe {
                        get_internal_gl().quad_gl.push_model_matrix(
                            Mat4::from_rotation_translation(local.rotation, local.center),
                        );
                    }
                    draw_primitive_gizmo(part.collider, part.size, pose.scale, color);
                    unsafe {
                        get_internal_gl().quad_gl.pop_model_matrix();
                    }
                }
            }
            ColliderKind::Mesh => {
                if let Ok(model) = mesh_model(scene, &scene.objects[index]) {
                    let local = mesh_local(pose, matrices.as_ref().unwrap()[index].0);
                    for (part, triangle) in model
                        .parts
                        .iter()
                        .flat_map(|part| {
                            part.indices
                                .as_chunks::<3>()
                                .0
                                .iter()
                                .map(move |triangle| (part, triangle))
                        })
                        .take(2048)
                    {
                        for edge in 0..3 {
                            let point = |index: u32| {
                                part.vertices
                                    .get(index as usize)
                                    .map(|v| local.transform_point3(Vec3::from_array(v.position)))
                            };
                            if let (Some(a), Some(b)) =
                                (point(triangle[edge]), point(triangle[(edge + 1) % 3]))
                            {
                                draw_line_3d(a, b, color);
                            }
                        }
                    }
                }
            }
            kind => draw_primitive_gizmo(kind, config.size, pose.scale, color),
        }
        unsafe {
            get_internal_gl().quad_gl.pop_model_matrix();
        }
    }
    set_default_camera();
}

fn draw_primitive_gizmo(
    kind: ColliderKind,
    dimensions: [f32; 3],
    scale: Vec3,
    color: macroquad::prelude::Color,
) {
    use macroquad::prelude::*;
    match kind {
        ColliderKind::Capsule => {
            let (half, radius) = capsule(dimensions, scale);
            for sign in [-1., 1.] {
                let center = Vec3::Y * half * sign;
                for i in 0..24 {
                    let angle = i as f32 * std::f32::consts::TAU / 24.;
                    let next = (i + 1) as f32 * std::f32::consts::TAU / 24.;
                    let radial = vec3(angle.cos(), 0., angle.sin()) * radius;
                    draw_line_3d(
                        center + radial,
                        center + vec3(next.cos(), 0., next.sin()) * radius,
                        color,
                    );
                    if i % 6 == 0 {
                        let mut previous = center + radial;
                        for j in 1..=8 {
                            let a = j as f32 * std::f32::consts::FRAC_PI_2 / 8.;
                            let end = center + radial * a.cos() + Vec3::Y * radius * sign * a.sin();
                            draw_line_3d(previous, end, color);
                            previous = end;
                        }
                        if sign > 0. {
                            draw_line_3d(center + radial, -center + radial, color);
                        }
                    }
                }
            }
        }
        ColliderKind::Box => draw_cube_wires(
            Vec3::ZERO,
            Vec3::from_array(dimensions) * scale * 1.002,
            color,
        ),
        ColliderKind::Sphere => draw_sphere_wires(
            Vec3::ZERO,
            dimensions[0] * scale.max_element() * 0.501,
            None,
            color,
        ),
        _ => {}
    }
}

/// Ray against the authored colliders without starting scripts or advancing the scene.
pub fn surface_ray(
    scene: &Scene,
    origin: [f32; 3],
    direction: [f32; 3],
    ignore: Option<u64>,
) -> Result<Option<RayHit>, String> {
    scene.validate_objects()?;
    let world = World::new(std::cell::RefCell::new(Physics::new(scene)?));
    Physics::raycast(&world, origin, direction, 100000., ignore)
}

pub fn surface_sweep(
    scene: &Scene,
    shape: SweepShape,
    origin: [f32; 3],
    motion: [f32; 3],
    ignore: Option<u64>,
) -> Result<Option<RayHit>, String> {
    scene.validate_objects()?;
    let world = World::new(std::cell::RefCell::new(Physics::new(scene)?));
    Physics::sweep(&world, shape, origin, motion, ignore)
}
