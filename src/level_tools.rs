//! Editor operations on ordinary scene geometry. The resulting mesh travels with the project.
use crate::{
    physics::{Body, ColliderKind},
    runtime::{Model, ModelVertex, Object, Part, Scene, Shape},
};
use macroquad::prelude::*;
use std::sync::Arc;

pub fn terrain(
    scene: &mut Scene,
    center: [f32; 3],
    cells: u16,
    spacing: f32,
) -> Result<u64, String> {
    if !(2..=128).contains(&cells)
        || !(0.1..=10.).contains(&spacing)
        || !Vec3::from_array(center).is_finite()
    {
        return Err("Invalid terrain grid.".into());
    }
    let n = u32::from(cells);
    let row = n + 1;
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    for z in 0..=n {
        for x in 0..=n {
            vertices.push(ModelVertex {
                position: [
                    (x as f32 - n as f32 * 0.5) * spacing,
                    0.,
                    (z as f32 - n as f32 * 0.5) * spacing,
                ],
                normal: [0., 1., 0.],
                uv: [x as f32 / n as f32, z as f32 / n as f32],
                color: [0.34, 0.52, 0.37, 1.],
            });
            if x < n && z < n {
                let i = z * row + x;
                indices.extend([i, i + row, i + 1, i + 1, i + row, i + row + 1]);
            }
        }
    }
    let mut o = Object::new("Terrain", Shape::Model(scene.models.len()));
    o.position = center;
    o.body = Some(Body {
        collider: ColliderKind::Mesh,
        ..Default::default()
    });
    let model = Model {
        name: "Terrain grid".into(),
        parts: vec![Part {
            surface: Default::default(),
            metallic_roughness: None,
            normal_map: None,
            emissive_texture: None,
            node: None,
            skin: None,
            influences: vec![],
            vertices,
            indices,
            texture: None,
        }]
        .into(),
        rig: None,
        lods: Default::default(),
    };
    scene.models.push(model);
    match scene.add_object(o) {
        Ok(id) => Ok(id),
        Err(e) => {
            scene.models.pop();
            Err(e)
        }
    }
}

pub fn sculpt(
    scene: &mut Scene,
    id: u64,
    point: [f32; 3],
    radius: f32,
    rise: f32,
) -> Result<(), String> {
    let i = scene.object_index(id)?;
    let Shape::Model(model) = scene.objects[i].shape else {
        return Err("Select a terrain mesh.".into());
    };
    if scene.models[model].rig.is_some()
        || !scene.models[model].lods.is_empty()
        || scene.models[model]
            .parts
            .iter()
            .any(|p| p.normal_map.is_some())
    {
        return Err("Sculpt a static mesh without LODs or normal maps.".into());
    }
    if !(0.05..=100.).contains(&radius)
        || !(-100. ..=100.).contains(&rise)
        || !Vec3::from_array(point).is_finite()
    {
        return Err("Invalid terrain brush.".into());
    }
    let world = scene.world_transforms()[i].0;
    if world.determinant().abs() < 1e-8 {
        return Err("Terrain has a singular transform.".into());
    }
    let inverse = world.inverse();
    let mut updated = scene.models[model].clone();
    let mut changed = false;
    for part in Arc::make_mut(&mut updated.parts) {
        for v in &mut part.vertices {
            let p = world.transform_point3(v.position.into());
            let d = vec2(p.x - point[0], p.z - point[2]).length() / radius;
            if d < 1. {
                v.position = inverse
                    .transform_point3(p + Vec3::Y * rise * (1. - d * d).powi(2))
                    .into();
                changed = true;
            }
        }
        let mut normals = vec![Vec3::ZERO; part.vertices.len()];
        for t in part.indices.chunks_exact(3) {
            let [a, b, c] =
                [t[0], t[1], t[2]].map(|i| Vec3::from_array(part.vertices[i as usize].position));
            let n = (b - a).cross(c - a);
            for &i in t {
                normals[i as usize] += n;
            }
        }
        for (v, n) in part.vertices.iter_mut().zip(normals) {
            if let Some(n) = n.try_normalize() {
                v.normal = n.into();
            }
        }
    }
    if !changed {
        return Err("No terrain vertex within the brush radius.".into());
    }
    if scene
        .objects
        .iter()
        .enumerate()
        .any(|(j, o)| j != i && o.shape == Shape::Model(model))
    {
        scene.objects[i].shape = Shape::Model(scene.models.len());
        scene.models.push(updated);
    } else {
        scene.models[model] = updated;
    }
    Ok(())
}
