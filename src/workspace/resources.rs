use super::*;
use std::sync::Arc;

impl Project {
    /// Validate a replacement against the complete project before publishing it.
    pub fn reimport_resource(&mut self, key: &str, file: &Path) -> Result<(), String> {
        let parts: Vec<_> = key.split('/').collect();
        let number = |s: &str| {
            s.parse::<u64>()
                .map_err(|_| format!("Invalid resource ID '{key}'."))
        };
        let index = |s: &str| {
            s.parse::<usize>()
                .map_err(|_| format!("Invalid resource slot '{key}'."))
        };
        match parts.as_slice() {
            ["model", id] => self.reimport_asset(SharedAsset::Model(number(id)?), file),
            ["script", id] => self.reimport_asset(SharedAsset::Script(number(id)?), file),
            ["model", id, "lod", lod, "part", part, "material", channel @ ..] => {
                let id = number(id)?;
                let mut model = self.models.get(&id).ok_or("Unknown model.")?.clone();
                let lod = index(lod)?;
                let parts = if lod == 0 {
                    &mut model.parts
                } else {
                    &mut Arc::make_mut(&mut model.lods)
                        .get_mut(lod - 1)
                        .ok_or("Unknown LOD.")?
                        .parts
                };
                let part = Arc::make_mut(parts)
                    .get_mut(index(part)?)
                    .ok_or("Unknown material.")?;
                let bytes = fs::read(file).map_err(|e| e.to_string())?;
                match channel {
                    [] => {
                        part.surface = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?
                    }
                    [name] => {
                        image::load_from_memory(&bytes).map_err(|e| e.to_string())?;
                        let texture = match *name {
                            "color" => part.texture.as_mut(),
                            "normal" => part.normal_map.as_mut().map(|m| &mut m.texture),
                            "emissive" => part.emissive_texture.as_mut(),
                            "metallic-roughness" => part.metallic_roughness.as_mut(),
                            _ => None,
                        }
                        .ok_or("Unknown texture channel.")?;
                        *texture = bytes;
                    }
                    _ => return Err("Unknown material channel.".into()),
                }
                self.reimport_model(id, model)
            }
            [kind @ ("scene" | "prefab"), id, tail @ ..] => {
                let prefab = *kind == "prefab";
                let mut draft = self.clone();
                let entries = if prefab {
                    &mut draft.prefabs
                } else {
                    &mut draft.scenes
                };
                let scene = &mut entries.get_mut(*id).ok_or("Missing resource owner.")?.scene;
                let bytes = fs::read(file).map_err(|e| e.to_string())?;
                match tail {
                    ["audio", cue] => {
                        *scene
                            .presentation
                            .sounds
                            .get_mut(*cue)
                            .ok_or("Unknown sound.")? = bytes.into()
                    }
                    ["atlas", name] => {
                        image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
                            .map_err(|e| e.to_string())?;
                        scene
                            .canvas2d
                            .as_mut()
                            .and_then(|c| c.atlases.get_mut(*name))
                            .ok_or("Unknown atlas.")?
                            .png = bytes.into();
                    }
                    ["object", id, "material"] => {
                        let i = scene.object_index(number(id)?)?;
                        let surface = scene.objects[i]
                            .surface
                            .as_mut()
                            .ok_or("Unknown material.")?;
                        *surface = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                    }
                    _ => return Err("Choose an audio, texture or material resource.".into()),
                }
                if prefab {
                    if let ["object", node, "material"] = tail {
                        let previous = self.expand(&self.prefabs[*id])?;
                        let updated = draft.expand(&draft.prefabs[*id])?;
                        let index = previous.object_index(number(node)?)?;
                        let before = serde_json::to_value(&previous.objects[index].surface)
                            .map_err(|e| e.to_string())?;
                        let after = serde_json::to_value(&updated.objects[index].surface)
                            .map_err(|e| e.to_string())?;
                        if let Some(fields) = after.as_object() {
                            for (field, value) in fields {
                                if before.get(field) != Some(value) {
                                    draft.propagate_property(
                                        id,
                                        previous.clone(),
                                        updated.clone(),
                                        index,
                                        &["surface".into(), field.clone()],
                                        None,
                                    )?;
                                }
                            }
                        }
                    }
                }
                draft.validate()?;
                *self = draft;
                Ok(())
            }
            _ => Err("This resource is edited through its scene or prefab.".into()),
        }
    }
}
