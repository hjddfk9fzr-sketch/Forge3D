//! Built-in object behaviours, evaluated in Inspector order before physics.
use macroquad::prelude::{EulerRot, Quat, Vec3};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Modifier {
    pub enabled: bool,
    pub behavior: Behavior,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Behavior {
    Rotate {
        degrees_per_second: [f32; 3],
    },
    Move {
        units_per_second: [f32; 3],
        local: bool,
    },
    LimitPosition {
        min: [f32; 3],
        max: [f32; 3],
    },
}

impl Behavior {
    pub fn choices() -> [Self; 3] {
        [
            Self::Rotate {
                degrees_per_second: [0., 45., 0.],
            },
            Self::Move {
                units_per_second: [1., 0., 0.],
                local: false,
            },
            Self::LimitPosition {
                min: [-5.; 3],
                max: [5.; 3],
            },
        ]
    }
    pub fn name(&self) -> &'static str {
        match self {
            Self::Rotate { .. } => "Rotate",
            Self::Move { .. } => "Move",
            Self::LimitPosition { .. } => "Limit position",
        }
    }
    pub(crate) fn valid(&self) -> bool {
        match self {
            Self::Rotate {
                degrees_per_second: v,
            }
            | Self::Move {
                units_per_second: v,
                ..
            } => v.iter().all(|n| n.is_finite()),
            Self::LimitPosition { min, max } => {
                (0..3).all(|i| min[i].is_finite() && max[i].is_finite() && min[i] <= max[i])
            }
        }
    }
    fn apply(&self, position: &mut [f32; 3], rotation: &mut [f32; 3], dt: f32) {
        match self {
            Self::Rotate { degrees_per_second } => {
                for i in 0..3 {
                    rotation[i] = (rotation[i] + degrees_per_second[i] * dt).rem_euclid(360.)
                }
            }
            Self::Move {
                units_per_second,
                local,
            } => {
                let mut velocity = Vec3::from_array(*units_per_second);
                if *local {
                    let [x, y, z] = rotation.map(f32::to_radians);
                    velocity = Quat::from_euler(EulerRot::XYZ, x, y, z) * velocity
                }
                *position = (Vec3::from_array(*position) + velocity * dt).to_array()
            }
            Self::LimitPosition { min, max } => {
                for i in 0..3 {
                    position[i] = position[i].clamp(min[i], max[i])
                }
            }
        }
    }
}
pub(crate) fn step(object: &mut crate::runtime::Object, dt: f32) {
    for m in &object.modifiers {
        if m.enabled {
            m.behavior
                .apply(&mut object.position, &mut object.rotation, dt)
        }
    }
}
