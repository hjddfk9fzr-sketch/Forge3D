//! Parametric skeletal layers and model-space IK.
use crate::animation::{BlendState, Clip, Node, Player, Pose, Property, Rig};
use macroquad::prelude::{Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Mixer {
    pub parameter: f32,
    pub layers: Vec<Layer>,
    pub root: Option<usize>,
    pub ik: Vec<Ik>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    pub weight: f32,
    /// An empty mask covers the complete skeleton.
    pub mask: Vec<usize>,
    pub samples: Vec<(f32, String)>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ik {
    pub tip: usize,
    pub chain: u8,
    pub target: [f32; 3],
    pub weight: f32,
}

impl Mixer {
    pub(crate) fn valid(&self, rig: &Rig) -> bool {
        self.parameter.is_finite()
            && self.layers.len() <= 16
            && self
                .root
                .is_none_or(|i| rig.nodes.get(i).is_some_and(|n| n.parent.is_none()))
            && self.layers.iter().all(|l| {
                (0.0..=1.).contains(&l.weight)
                    && l.mask.iter().all(|&i| i < rig.nodes.len())
                    && !l.samples.is_empty()
                    && l.samples.len() <= 64
                    && l.samples.windows(2).all(|p| p[0].0 < p[1].0)
                    && l.samples
                        .iter()
                        .all(|(p, s)| p.is_finite() && rig.clips.iter().any(|c| &c.name == s))
            })
            && self.ik.len() <= 16
            && self.ik.iter().all(|i| {
                i.tip < rig.nodes.len()
                    && (1..=16).contains(&i.chain)
                    && i.target.iter().all(|v| v.is_finite())
                    && (0.0..=1.).contains(&i.weight)
            })
    }
    pub(crate) fn pose(
        &self,
        rig: &Rig,
        player: Option<&Player>,
        blend: Option<&BlendState>,
    ) -> Pose {
        let mut nodes = blend.map_or_else(|| rig.sample(player), |b| b.sample(rig));
        let phase = player
            .and_then(|p| {
                rig.clips
                    .iter()
                    .find(|c| c.name == p.clip)
                    .map(|c| p.time / c.duration.max(f32::EPSILON))
            })
            .unwrap_or(0.);
        for layer in &self.layers {
            let i = layer.samples.partition_point(|(p, _)| *p <= self.parameter);
            let Some(a) = layer.samples.get(i.saturating_sub(1)) else {
                continue;
            };
            let b = layer.samples.get(i).unwrap_or(a);
            let t = if b.0 > a.0 {
                ((self.parameter - a.0) / (b.0 - a.0)).clamp(0., 1.)
            } else {
                0.
            };
            let sample = |name: &str| {
                let duration = rig
                    .clips
                    .iter()
                    .find(|c| c.name == name)
                    .map_or(0., |c| c.duration);
                rig.sample(Some(&Player {
                    clip: name.into(),
                    time: phase * duration,
                    ..Default::default()
                }))
            };
            let (left, right) = (sample(&a.1), sample(&b.1));
            for (n, node) in nodes.iter_mut().enumerate() {
                if layer.mask.is_empty() || layer.mask.contains(&n) {
                    *node = mix(node, &mix(&left[n], &right[n], t), layer.weight)
                }
            }
        }
        if let Some(r) = self.root.filter(|r| *r < nodes.len()) {
            nodes[r].position = rig.nodes[r].position
        }
        for ik in &self.ik {
            if ik.tip >= nodes.len() {
                continue;
            }
            for _ in 0..4 {
                let mut parent = nodes[ik.tip].parent;
                for _ in 0..ik.chain {
                    let Some(j) = parent else { break };
                    let transform = global(&nodes, j);
                    let tip = global(&nodes, ik.tip).transform_point3(Vec3::ZERO);
                    let inv = transform.inverse();
                    let a = inv.transform_point3(tip).normalize_or_zero();
                    let b = inv.transform_point3(ik.target.into()).normalize_or_zero();
                    if a.length_squared() > 0.9 && b.length_squared() > 0.9 {
                        let delta = Quat::IDENTITY.slerp(Quat::from_rotation_arc(a, b), ik.weight);
                        nodes[j].rotation = (Quat::from_array(nodes[j].rotation) * delta)
                            .normalize()
                            .to_array();
                    }
                    parent = nodes[j].parent;
                }
            }
        }
        rig.compose(&nodes)
    }
}
fn global(nodes: &[Node], mut j: usize) -> Mat4 {
    let mut m = Mat4::IDENTITY;
    loop {
        let n = &nodes[j];
        m = Mat4::from_scale_rotation_translation(
            n.scale.into(),
            Quat::from_array(n.rotation).normalize(),
            n.position.into(),
        ) * m;
        let Some(p) = n.parent else { return m };
        j = p
    }
}
fn mix(a: &Node, b: &Node, t: f32) -> Node {
    Node {
        parent: a.parent,
        position: Vec3::from_array(a.position)
            .lerp(b.position.into(), t)
            .to_array(),
        scale: Vec3::from_array(a.scale).lerp(b.scale.into(), t).to_array(),
        rotation: Quat::from_array(a.rotation)
            .normalize()
            .slerp(Quat::from_array(b.rotation).normalize(), t)
            .to_array(),
    }
}
pub(crate) fn displacement(clip: &Clip, root: usize, p: &Player, dt: f32) -> Vec3 {
    let Some(track) = clip
        .tracks
        .iter()
        .find(|t| t.node == root && t.property == Property::Translation)
    else {
        return Vec3::ZERO;
    };
    if !p.playing || clip.duration <= 0. {
        return Vec3::ZERO;
    }
    let d = clip.duration;
    let start = if p.looping {
        p.time.rem_euclid(d)
    } else {
        p.time.clamp(0., d)
    };
    let end = start + p.speed * dt;
    let at = |t| track.sample(t).truncate();
    if p.looping {
        at(end.rem_euclid(d)) - at(start) + (at(d) - at(0.)) * (end / d).floor()
    } else {
        at(end.clamp(0., d)) - at(start)
    }
}
/// Rigs sharing an indexed bind skeleton can exchange clips without remapping vertices.
pub fn transfer(source: &Rig, target: &mut Rig, name: &str) -> Result<(), String> {
    if source.nodes != target.nodes {
        return Err("Clip transfer requires matching indexed bind skeletons".into());
    }
    if target.clips.iter().any(|c| c.name == name) {
        return Err("Destination already contains this clip".into());
    }
    let clip = source
        .clips
        .iter()
        .find(|c| c.name == name)
        .ok_or("Unknown source clip")?;
    target.clips.push(clip.clone());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        animation::{Interpolation, Track},
        runtime::Scene,
    };

    #[test]
    fn root_translation_handles_reverse_and_multiple_wraps() {
        let clip = Clip {
            name: "stride".into(),
            duration: 1.,
            markers: vec![],
            tracks: vec![Track {
                node: 0,
                property: Property::Translation,
                interpolation: Interpolation::Linear,
                times: vec![0., 1.],
                values: vec![[0.; 4], [1., 0., 0., 0.]],
            }],
        };
        for speed in [-2.5, 2.5] {
            let p = Player {
                time: 0.75,
                speed,
                ..Default::default()
            };
            assert!((displacement(&clip, 0, &p, 1.).x - speed).abs() < 0.00001);
        }
    }

    #[test]
    fn copy_clip_requires_matching_bind_skeleton_and_unique_name() {
        let scene = Scene::rendering_demo();
        let original = scene.models[0].rig.as_deref().unwrap();
        let mut dest = original.clone();
        let removed = dest.clips.remove(0);
        transfer(original, &mut dest, &removed.name).unwrap();
        assert_eq!(dest.clips.last(), Some(&removed));
        assert!(transfer(original, &mut dest, &removed.name).is_err());
        dest.clips.pop();
        dest.nodes[0].position[0] = 1.;
        assert!(transfer(original, &mut dest, &removed.name).is_err());
    }
}
