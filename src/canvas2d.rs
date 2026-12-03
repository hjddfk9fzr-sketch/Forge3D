//! Scene-local 2D assets and orthographic rendering. Coordinates are Y-down.
use crate::runtime::Scene;
use macroquad::prelude::*;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};
#[path = "canvas2d/physics.rs"]
pub(crate) mod physics;

#[path = "canvas2d/effects.rs"]
pub(crate) mod effects;
#[path = "canvas2d/rigid.rs"]
mod rigid;
pub use rigid::{objects_at, raycast, RayHit};

pub const MAX_WIDTH: u16 = 256;
pub const MAX_HEIGHT: u16 = 128;
pub const MAX_LAYERS: usize = 16;
pub const MAX_ATLASES: usize = 32;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Canvas {
    pub width: u16,
    pub height: u16,
    pub background: [u8; 4],
    pub gravity: f32,
    pub layers: Vec<TileLayer>,
    #[serde(default)]
    pub brushes: BTreeMap<String, Brush>,
    #[serde(default)]
    pub pixels_per_unit: u16,
    #[serde(default)]
    pub lights: Vec<Light>,
    #[serde(default)]
    pub emitters: Vec<Emitter>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub atlases: BTreeMap<String, Atlas>,
    #[serde(skip)]
    pub(crate) time: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Atlas {
    pub png: Arc<[u8]>,
    pub frame_width: u16,
    pub frame_height: u16,
}

impl Atlas {
    pub fn size(&self) -> Option<(u16, u16)> {
        let header = self.png.get(..24)?;
        if header[..8] != *b"\x89PNG\r\n\x1a\n"
            || &header[12..16] != b"IHDR"
            || self.png.len() > 8 * 1024 * 1024
        {
            return None;
        }
        let dim = |index| {
            u16::try_from(u32::from_be_bytes(
                header[index..index + 4].try_into().ok()?,
            ))
            .ok()
            .filter(|dim| (1..=2048).contains(dim))
        };
        Some((dim(16)?, dim(20)?))
    }

    pub fn frames(&self) -> usize {
        self.size()
            .filter(|(w, h)| {
                self.frame_width > 0
                    && self.frame_height > 0
                    && w.is_multiple_of(self.frame_width)
                    && h.is_multiple_of(self.frame_height)
            })
            .map_or(0, |(w, h)| {
                usize::from(w / self.frame_width) * usize::from(h / self.frame_height)
            })
    }

    fn rect(&self, frame: usize) -> Rect {
        let columns = usize::from(self.size().unwrap().0 / self.frame_width);
        let w = f32::from(self.frame_width);
        let h = f32::from(self.frame_height);
        Rect::new(
            (frame % columns) as f32 * w,
            (frame / columns) as f32 * h,
            w,
            h,
        )
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TileLayer {
    pub name: String,
    pub depth: i16,
    pub solid: bool,
    #[serde(default = "one")]
    pub parallax: f32,
    /// First atlas tile of the 16 variants, indexed by N/E/S/W connection bits.
    #[serde(default)]
    pub autotile: Option<u16>,
    pub color: [u8; 4],
    pub atlas: Option<String>,
    /// Zero is empty. Other values are one-based atlas frame indices.
    pub cells: Vec<u16>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sprite {
    pub atlas: String,
    pub first: u16,
    pub frames: u16,
    pub fps: f32,
    pub depth: i16,
    pub size: [f32; 2],
}

impl Sprite {
    pub fn frame_at(&self, time: f32) -> usize {
        usize::from(self.first)
            + ((time.max(0.) * self.fps) as usize % usize::from(self.frames.max(1)))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BodyKind {
    #[default]
    Static,
    Dynamic,
    Character,
    Sensor,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Body {
    #[serde(default)]
    pub polygon: Vec<[f32; 2]>,
    #[serde(default)]
    pub material: Material,
    /// World-space pivot of a dynamic body.
    #[serde(default)]
    pub hinge: Option<[f32; 2]>,
    #[serde(default)]
    pub velocity: [f32; 2],
    pub kind: BodyKind,
    pub size: [f32; 2],
    pub jump_speed: f32,
}

fn one() -> f32 {
    1.
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Material {
    pub friction: f32,
    pub restitution: f32,
    pub density: f32,
}
impl Default for Material {
    fn default() -> Self {
        Self {
            friction: 0.5,
            restitution: 0.,
            density: 1.,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Brush {
    pub width: u16,
    pub tiles: Vec<u16>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Light {
    pub position: [f32; 2],
    pub radius: f32,
    pub color: [u8; 4],
    pub shadows: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Emitter {
    pub position: [f32; 2],
    pub velocity: [f32; 2],
    pub spread: f32,
    pub lifetime: f32,
    pub count: u16,
    pub color: [u8; 4],
}

impl Default for Body {
    fn default() -> Self {
        Self {
            polygon: vec![],
            material: Default::default(),
            hinge: None,
            velocity: [0.; 2],
            kind: BodyKind::Static,
            size: [0.8, 0.9],
            jump_speed: 11.,
        }
    }
}

impl Canvas {
    pub fn view_area(&self, target: Vec3, height: f32, aspect: f32, viewport_height: f32) -> Rect {
        if self.pixels_per_unit == 0 || viewport_height <= 0. {
            return area(target, height, aspect);
        }
        let ppu = f32::from(self.pixels_per_unit);
        let scale = (viewport_height / (height * ppu)).round().max(1.);
        let density = scale * ppu;
        let mut rect = area(target, viewport_height / density, aspect);
        rect.x = (rect.x * density).round() / density;
        rect.y = (rect.y * density).round() / density;
        rect
    }

    pub fn new(width: u16, height: u16) -> Self {
        let mut canvas = Self {
            width: width.clamp(1, MAX_WIDTH),
            height: height.clamp(1, MAX_HEIGHT),
            background: [24, 33, 54, 255],
            gravity: 27.,
            brushes: Default::default(),
            pixels_per_unit: 0,
            lights: vec![],
            emitters: vec![],
            layers: Vec::new(),
            atlases: BTreeMap::new(),
            time: 0.,
        };
        canvas.add_layer("Ground", true);
        canvas
    }

    pub fn add_layer(&mut self, name: &str, solid: bool) {
        if self.layers.len() < MAX_LAYERS {
            self.layers.push(TileLayer {
                name: name.into(),
                depth: 0,
                parallax: 1.,
                autotile: None,
                solid,
                color: [57, 121, 114, 255],
                atlas: None,
                cells: vec![0; usize::from(self.width) * usize::from(self.height)],
            });
        }
    }

    pub fn resize(&mut self, width: u16, height: u16) {
        let width = width.clamp(1, MAX_WIDTH);
        let height = height.clamp(1, MAX_HEIGHT);
        if (width, height) == (self.width, self.height) {
            return;
        }
        for layer in &mut self.layers {
            let mut cells = vec![0; usize::from(width) * usize::from(height)];
            let count = usize::from(width.min(self.width));
            for y in 0..usize::from(height.min(self.height)) {
                let a = y * usize::from(width);
                let b = y * usize::from(self.width);
                cells[a..a + count].copy_from_slice(&layer.cells[b..b + count]);
            }
            layer.cells = cells;
        }
        self.width = width;
        self.height = height;
    }

    pub fn paint(&mut self, layer: usize, x: i32, y: i32, tile: u16) {
        if let Some(index) = self.index(x, y) {
            if let Some(layer) = self.layers.get_mut(layer) {
                let max = layer
                    .atlas
                    .as_ref()
                    .and_then(|id| self.atlases.get(id))
                    .map_or(u16::MAX, |atlas| {
                        atlas.frames().min(usize::from(u16::MAX)) as u16
                    });
                layer.cells[index] = tile.min(max);
            }
        }
    }

    pub fn stamp(&mut self, layer: usize, x: i32, y: i32, brush: &Brush, erase: bool) {
        if brush.width == 0 {
            return;
        }
        for (i, &tile) in brush.tiles.iter().enumerate() {
            if tile != 0 {
                self.paint(
                    layer,
                    x + (i % usize::from(brush.width)) as i32,
                    y + (i / usize::from(brush.width)) as i32,
                    if erase { 0 } else { tile },
                );
            }
        }
    }

    pub fn tile_frame(&self, layer: &TileLayer, x: i32, y: i32) -> u16 {
        let tile = self.index(x, y).map_or(0, |i| layer.cells[i]);
        if tile == 0 {
            return 0;
        }
        let Some(first) = layer.autotile else {
            return tile;
        };
        let mask = [(0, -1), (1, 0), (0, 1), (-1, 0)]
            .into_iter()
            .enumerate()
            .fold(0, |mask, (bit, (dx, dy))| {
                mask | (u16::from(
                    self.index(x + dx, y + dy)
                        .is_some_and(|i| layer.cells[i] != 0),
                ) << bit)
            });
        first.saturating_add(mask)
    }

    fn index(&self, x: i32, y: i32) -> Option<usize> {
        ((0..i32::from(self.width)).contains(&x) && (0..i32::from(self.height)).contains(&y))
            .then(|| y as usize * usize::from(self.width) + x as usize)
    }

    pub fn solid(&self, x: i32, y: i32) -> bool {
        self.index(x, y).is_some_and(|index| {
            self.layers
                .iter()
                .any(|layer| layer.solid && layer.cells[index] != 0)
        })
    }

    pub(crate) fn validate(&self, scene: &Scene) -> Result<(), String> {
        if !(1..=MAX_WIDTH).contains(&self.width)
            || !(1..=MAX_HEIGHT).contains(&self.height)
            || !(0. ..=200.).contains(&self.gravity)
            || self.layers.len() > MAX_LAYERS
            || self.atlases.len() > MAX_ATLASES
            || self
                .atlases
                .iter()
                .any(|(id, atlas)| !crate::game::valid_id(id) || atlas.frames() == 0)
        {
            return Err("Invalid 2D canvas or atlas.".into());
        }
        let finite_point = |p: [f32; 2]| p.iter().all(|v| v.abs() <= 100_000.);
        if self.pixels_per_unit > 256
            || self.brushes.len() > 64
            || self.brushes.iter().any(|(id, b)| {
                !crate::game::valid_id(id)
                    || b.width == 0
                    || b.width > 16
                    || b.tiles.is_empty()
                    || b.tiles.len() > usize::from(b.width) * 16
                    || !b.tiles.len().is_multiple_of(usize::from(b.width))
            })
            || self.lights.len() > 32
            || self
                .lights
                .iter()
                .any(|l| !finite_point(l.position) || !(0.05..=64.).contains(&l.radius))
            || self.emitters.len() > 32
            || self.emitters.iter().any(|e| {
                !finite_point(e.position)
                    || !finite_point(e.velocity)
                    || !(0.05..=60.).contains(&e.lifetime)
                    || !(0. ..=100.).contains(&e.spread)
                    || e.count > 256
            })
        {
            return Err("Invalid 2D brush, camera or effect.".into());
        }
        for layer in &self.layers {
            let frames = layer
                .atlas
                .as_ref()
                .map(|id| self.atlases.get(id).map_or(0, Atlas::frames));
            if !(0. ..=2.).contains(&layer.parallax)
                || (layer.solid && layer.parallax != 1.)
                || layer.autotile.is_some_and(|first| {
                    first == 0 || usize::from(first) + 15 > frames.unwrap_or(0)
                })
                || layer.cells.len() != usize::from(self.width) * usize::from(self.height)
                || frames == Some(0)
                || frames.is_some_and(|max| layer.cells.iter().any(|&tile| usize::from(tile) > max))
            {
                return Err(format!("Invalid 2D layer '{}'.", layer.name));
            }
        }
        for object in &scene.objects {
            if object.body2d.as_ref().is_some_and(|body| {
                !rigid::valid_body(body)
                    || object.parent.is_some()
                    || body.size.iter().any(|size| !(0.01..=32.).contains(size))
                    || !(0. ..=100.).contains(&body.jump_speed)
                    || !(0. ..=100.).contains(&object.speed)
            }) {
                return Err(format!("Invalid 2D body on '{}'.", object.name));
            }
            if object.sprite2d.as_ref().is_some_and(|sprite| {
                sprite.frames == 0
                    || !(0. ..=120.).contains(&sprite.fps)
                    || sprite.size.iter().any(|d| !(0.01..=128.).contains(d))
                    || self.atlases.get(&sprite.atlas).is_none_or(|a| {
                        usize::from(sprite.first) + usize::from(sprite.frames) > a.frames()
                    })
            }) {
                return Err(format!("Invalid 2D sprite on '{}'.", object.name));
            }
        }
        Ok(())
    }
}

#[derive(Default)]
pub(crate) struct Render {
    textures: HashMap<String, (Arc<[u8]>, Option<Texture2D>)>,
}

fn rgba(c: [u8; 4]) -> Color {
    Color::from_rgba(c[0], c[1], c[2], c[3])
}

impl Render {
    pub fn draw(&mut self, scene: &Scene, view: &Camera3D, grid: bool, selected: Option<usize>) {
        let Some(canvas) = &scene.canvas2d else {
            return;
        };
        let height = view.position.distance(view.target).max(0.25);
        let aspect = view
            .aspect
            .unwrap_or_else(|| screen_width() / screen_height().max(1.));
        let viewport_height = view.viewport.map_or_else(
            || macroquad::miniquad::window::screen_size().1,
            |v| v.3 as f32,
        );
        let area = canvas.view_area(view.target, height, aspect, viewport_height);
        let mut camera = Camera2D::from_display_rect(area);
        // On the window framebuffer Macroquad flips the camera's Y zoom.
        camera.zoom.y = -camera.zoom.y;
        camera.viewport = view.viewport;
        set_camera(&camera);
        draw_rectangle(area.x, area.y, area.w, area.h, rgba(canvas.background));
        self.textures
            .retain(|name, _| canvas.atlases.contains_key(name));
        for (name, atlas) in &canvas.atlases {
            if self
                .textures
                .get(name)
                .is_none_or(|(png, _)| !Arc::ptr_eq(png, &atlas.png))
            {
                let texture = Image::from_file_with_format(&atlas.png, Some(ImageFormat::Png))
                    .ok()
                    .map(|image| {
                        let texture = Texture2D::from_image(&image);
                        texture.set_filter(FilterMode::Nearest);
                        texture
                    });
                self.textures
                    .insert(name.clone(), (atlas.png.clone(), texture));
            }
        }
        primitives(
            scene,
            canvas,
            area,
            |destination, texture, color, rotation| {
                if let Some((id, source)) = texture {
                    if let Some((_, Some(texture))) = self.textures.get(id) {
                        draw_texture_ex(
                            texture,
                            destination.x,
                            destination.y,
                            WHITE,
                            DrawTextureParams {
                                dest_size: Some(vec2(destination.w, destination.h)),
                                source: Some(source),
                                rotation,
                                ..Default::default()
                            },
                        );
                    }
                } else {
                    draw_rectangle(
                        destination.x,
                        destination.y,
                        destination.w,
                        destination.h,
                        rgba(color),
                    );
                }
            },
        );
        self::effects::draw(scene, canvas, area);
        if grid {
            for x in 0..=canvas.width {
                draw_line(
                    f32::from(x),
                    0.,
                    f32::from(x),
                    f32::from(canvas.height),
                    0.022,
                    Color::new(1., 1., 1., 0.12),
                );
            }
            for y in 0..=canvas.height {
                draw_line(
                    0.,
                    f32::from(y),
                    f32::from(canvas.width),
                    f32::from(y),
                    0.022,
                    Color::new(1., 1., 1., 0.12),
                );
            }
        }
        if let Some(index) = selected.filter(|&i| i < scene.objects.len()) {
            let p = scene.world_transforms()[index]
                .0
                .transform_point3(Vec3::ZERO);
            let object = &scene.objects[index];
            if let Some(body) = &object.body2d {
                let [w, h] = body.size;
                let corners = [
                    [-w / 2., -h / 2.],
                    [w / 2., -h / 2.],
                    [w / 2., h / 2.],
                    [-w / 2., h / 2.],
                ];
                let vertices = if body.polygon.is_empty() {
                    corners.as_slice()
                } else {
                    &body.polygon
                };
                let rotation = Vec2::from_angle(object.rotation[2].to_radians());
                for (a, b) in vertices.iter().zip(vertices.iter().cycle().skip(1)) {
                    let a = p.truncate() + rotation.rotate(Vec2::from_array(*a));
                    let b = p.truncate() + rotation.rotate(Vec2::from_array(*b));
                    draw_line(a.x, a.y, b.x, b.y, 0.045, YELLOW);
                }
                if let Some([x, y]) = body.hinge {
                    draw_line(p.x, p.y, x, y, 0.035, ORANGE);
                    draw_circle_lines(x, y, 0.12, 0.035, ORANGE);
                }
            } else {
                draw_rectangle_lines(p.x - 0.55, p.y - 0.55, 1.1, 1.1, 0.05, YELLOW);
            }
        }
        set_default_camera();
    }
}

pub(crate) fn area(target: Vec3, height: f32, aspect: f32) -> Rect {
    let width = height * aspect;
    Rect::new(
        target.x - width * 0.5,
        target.y - height * 0.5,
        width,
        height,
    )
}

fn tile_source<'a>(canvas: &Canvas, id: &'a str, frame: usize) -> Option<(&'a str, Rect)> {
    let atlas = canvas
        .atlases
        .get(id)
        .filter(|atlas| frame < atlas.frames())?;
    Some((id, atlas.rect(frame)))
}

pub(crate) fn primitives(
    scene: &Scene,
    canvas: &Canvas,
    area: Rect,
    mut draw: impl FnMut(Rect, Option<(&str, Rect)>, [u8; 4], f32),
) {
    let world = scene.world_transforms();
    let mut items: Vec<_> = canvas
        .layers
        .iter()
        .enumerate()
        .map(|(i, l)| (l.depth, false, i))
        .collect();
    items.extend(scene.objects.iter().enumerate().filter_map(|(i, o)| {
        o.sprite2d
            .as_ref()
            .filter(|_| world[i].1)
            .map(|s| (s.depth, true, i))
    }));
    items.sort_unstable();
    for (_, sprite, index) in items {
        if sprite {
            let s = scene.objects[index].sprite2d.as_ref().unwrap();
            let matrix = world[index].0;
            let p = matrix.transform_point3(Vec3::ZERO);
            let size = vec2(
                s.size[0] * matrix.x_axis.truncate().length(),
                s.size[1] * matrix.y_axis.truncate().length(),
            );
            let destination = Rect::new(p.x - size.x * 0.5, p.y - size.y * 0.5, size.x, size.y);
            draw(
                destination,
                tile_source(canvas, &s.atlas, s.frame_at(canvas.time)),
                [0; 4],
                matrix.x_axis.y.atan2(matrix.x_axis.x),
            );
        } else {
            let layer = &canvas.layers[index];
            let origin = vec2(area.x + area.w * 0.5, area.y + area.h * 0.5) * (1. - layer.parallax);
            let area = Rect::new(area.x - origin.x, area.y - origin.y, area.w, area.h);
            let bound = |n: f32, max: u16| n.clamp(0., f32::from(max)) as usize;
            for y in
                bound(area.y.floor(), canvas.height)..bound((area.y + area.h).ceil(), canvas.height)
            {
                for x in bound(area.x.floor(), canvas.width)
                    ..bound((area.x + area.w).ceil(), canvas.width)
                {
                    let tile = canvas.tile_frame(layer, x as i32, y as i32);
                    if tile == 0 {
                        continue;
                    }
                    let destination = Rect::new(x as f32 + origin.x, y as f32 + origin.y, 1., 1.);
                    if let Some(id) = &layer.atlas {
                        draw(
                            destination,
                            tile_source(canvas, id, usize::from(tile) - 1),
                            [0; 4],
                            0.,
                        );
                    } else {
                        draw(destination, None, layer.color, 0.);
                    }
                }
            }
        }
    }
}

pub fn empty_2d() -> Scene {
    let mut scene = Scene::empty();
    scene.title = "Untitled 2D Scene".into();
    scene.canvas2d = Some(Canvas::new(40, 18));
    scene.camera.target = [10., 8., 0.];
    scene.camera.distance = 12.;
    scene
}
