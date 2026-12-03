use super::{rgba, rigid::Queries, Canvas};
use crate::runtime::Scene;
use macroquad::prelude::*;

/// Layers of translucent visibility fans create a falloff limited by colliders.
pub(crate) fn triangles(
    scene: &Scene,
    canvas: &Canvas,
    area: Rect,
    mut draw: impl FnMut(Vec2, Vec2, Vec2, [u8; 4]),
) {
    const RAYS: usize = 80;
    const RINGS: usize = 12;
    let mut queries = None;
    for light in &canvas.lights {
        let center = Vec2::from_array(light.position);
        if !area.overlaps(&Rect::new(
            center.x - light.radius,
            center.y - light.radius,
            light.radius * 2.,
            light.radius * 2.,
        )) {
            continue;
        }
        let rays: Vec<_> = (0..RAYS)
            .map(|i| {
                let a = i as f32 * std::f32::consts::TAU / RAYS as f32;
                let dir = vec2(a.cos(), a.sin());
                let distance = if light.shadows {
                    queries
                        .get_or_insert_with(|| Queries::new(scene))
                        .cast(canvas, light.position, dir.to_array(), light.radius, None)
                        .map_or(light.radius, |h| h.distance)
                } else {
                    light.radius
                };
                (dir, distance)
            })
            .collect();
        let mut color = light.color;
        color[3] = (f32::from(color[3]) / RINGS as f32).round() as u8;
        for ring in 1..=RINGS {
            let r = light.radius * ring as f32 / RINGS as f32;
            for i in 0..RAYS {
                let (d, a) = rays[i];
                let (e, b) = rays[(i + 1) % RAYS];
                draw(center, center + d * r.min(a), center + e * r.min(b), color);
            }
        }
    }
    for em in &canvas.emitters {
        for i in 0..em.count {
            let f = f32::from(i);
            let age = (canvas.time + em.lifetime * f / f32::from(em.count)).rem_euclid(em.lifetime);
            let a = f * 2.399963;
            let v = Vec2::from_array(em.velocity) + vec2(a.cos(), a.sin()) * em.spread;
            let p = Vec2::from_array(em.position) + v * age;
            if !area.contains(p) {
                continue;
            }
            let mut color = em.color;
            color[3] = (f32::from(color[3]) * (1. - age / em.lifetime)) as u8;
            let s = 0.055;
            draw(p + vec2(-s, s), p + vec2(s, s), p + vec2(0., -s), color);
        }
    }
}

pub(super) fn draw(scene: &Scene, canvas: &Canvas, area: Rect) {
    triangles(scene, canvas, area, |a, b, c, color| {
        draw_triangle(a, b, c, rgba(color))
    });
}
