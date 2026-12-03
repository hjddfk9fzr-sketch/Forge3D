//! Frame-indexed authored sequences shared by the editor and exported players.
use crate::runtime::Scene;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Ease {
    Hold,
    Linear,
    #[default]
    Smooth,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Channel {
    X,
    Y,
    Z,
    Pitch,
    Yaw,
    Roll,
    ScaleX,
    ScaleY,
    ScaleZ,
    Distance,
    Blend,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Key {
    pub frame: u32,
    pub value: f32,
    pub ease: Ease,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Curve {
    /// None selects the gameplay camera.
    pub object: Option<u64>,
    pub channel: Channel,
    pub keys: Vec<Key>,
}

impl Curve {
    pub fn sample(&self, frame: f32) -> Option<f32> {
        let i = self.keys.partition_point(|k| k.frame as f32 <= frame);
        let a = self.keys.get(i.saturating_sub(1))?;
        let Some(b) = self.keys.get(i) else {
            return Some(a.value);
        };
        if i == 0 {
            return Some(a.value);
        }
        let t = (frame - a.frame as f32) / (b.frame - a.frame) as f32;
        let t = match a.ease {
            Ease::Hold => 0.,
            Ease::Linear => t,
            Ease::Smooth => t * t * (3. - 2. * t),
        };
        Some(a.value + (b.value - a.value) * t)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Cue {
    Sound(String),
    Event { object: u64, name: String },
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Timeline {
    pub fps: u32,
    pub frames: u32,
    pub delay: f32,
    pub curves: Vec<Curve>,
    pub cues: Vec<(u32, Cue)>,
}
impl Default for Timeline {
    fn default() -> Self {
        Self {
            fps: 30,
            frames: 90,
            delay: 0.,
            curves: vec![],
            cues: vec![],
        }
    }
}
impl Timeline {
    pub fn validate(&self, scene: &Scene) -> Result<(), String> {
        use Channel::*;
        if !(1..=240).contains(&self.fps)
            || !(1..=100000).contains(&self.frames)
            || !(0.0..=3600.).contains(&self.delay)
            || self.curves.len() > 1024
            || self.cues.len() > 256
        {
            return Err("Invalid sequence duration or track count".into());
        }
        for (i, c) in self.curves.iter().enumerate() {
            let valid = match c.object {
                Some(id) => scene.object_index(id).is_ok() && c.channel != Distance,
                None => matches!(c.channel, X | Y | Z | Pitch | Yaw | Distance),
            };
            if !valid
                || self.curves[..i]
                    .iter()
                    .any(|a| a.object == c.object && a.channel == c.channel)
                || c.keys.is_empty()
                || c.keys.len() > 8192
                || c.keys.windows(2).any(|p| p[0].frame >= p[1].frame)
                || c.keys.iter().any(|k| {
                    k.frame > self.frames
                        || !k.value.is_finite()
                        || (c.channel == Distance && k.value < 0.1)
                })
            {
                return Err(format!("Invalid sequence curve {i}"));
            }
        }
        for (f, c) in &self.cues {
            if *f > self.frames
                || !match c {
                    Cue::Sound(s) => scene.presentation.sounds.contains_key(s),
                    Cue::Event { object, name } => {
                        scene.object_index(*object).is_ok() && !name.trim().is_empty()
                    }
                }
            {
                return Err("Invalid sequence cue".into());
            }
        }
        Ok(())
    }

    pub fn apply(&self, scene: &mut Scene, frame: f32) {
        use Channel::*;
        for c in &self.curves {
            let Some(v) = c.sample(frame) else { continue };
            if let Some(id) = c.object {
                let Ok(i) = scene.object_index(id) else {
                    continue;
                };
                let o = &mut scene.objects[i];
                match c.channel {
                    X => o.position[0] = v,
                    Y => o.position[1] = v,
                    Z => o.position[2] = v,
                    Pitch => o.rotation[0] = v,
                    Yaw => o.rotation[1] = v,
                    Roll => o.rotation[2] = v,
                    ScaleX => o.scale[0] = v,
                    ScaleY => o.scale[1] = v,
                    ScaleZ => o.scale[2] = v,
                    Blend => {
                        if let Some(m) = &mut o.mixer {
                            m.parameter = v
                        }
                    }
                    Distance => {}
                }
            } else {
                let cam = &mut scene.camera;
                match c.channel {
                    X => cam.target[0] = v,
                    Y => cam.target[1] = v,
                    Z => cam.target[2] = v,
                    Yaw => cam.yaw = v,
                    Pitch => cam.pitch = v,
                    Distance => cam.distance = v,
                    _ => {}
                }
            }
        }
    }
}
