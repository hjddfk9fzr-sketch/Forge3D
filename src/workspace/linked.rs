use super::*;
use crate::runtime::PrefabLink;
use serde_json::Value;

#[derive(Debug)]
pub struct Override {
    pub path: Vec<String>,
    pub inherited: Option<Value>,
    pub local: Option<Value>,
}

fn json(object: &Object) -> Result<Value, String> {
    serde_json::to_value(object).map_err(|e| e.to_string())
}

fn difference(
    path: &mut Vec<String>,
    inherited: Option<&Value>,
    local: Option<&Value>,
    out: &mut Vec<Override>,
) {
    if inherited == local {
        return;
    }
    if let (Some(Value::Object(a)), Some(Value::Object(b))) = (inherited, local) {
        for key in a
            .keys()
            .chain(b.keys())
            .collect::<std::collections::BTreeSet<_>>()
        {
            path.push(key.clone());
            difference(path, a.get(key), b.get(key), out);
            path.pop();
        }
    } else {
        out.push(Override {
            path: path.clone(),
            inherited: inherited.cloned(),
            local: local.cloned(),
        });
    }
}

fn value_at<'a>(value: &'a Value, path: &[String]) -> Option<&'a Value> {
    path.iter().try_fold(value, |v, k| v.get(k))
}

fn patch(object: &mut Object, path: &[String], new: Option<&Value>) -> Result<(), String> {
    let mut value = json(object)?;
    let (key, parents) = path.split_last().ok_or("Missing property.")?;
    let parent = parents
        .iter()
        .try_fold(&mut value, |v, k| v.get_mut(k))
        .and_then(Value::as_object_mut)
        .ok_or("Missing parent property.")?;
    if let Some(new) = new {
        parent.insert(key.clone(), new.clone());
    } else {
        parent.remove(key);
    }
    *object = serde_json::from_value(value).map_err(|e| e.to_string())?;
    Ok(())
}

// Asset slots belong to individual scenes. Compare and transfer them in the destination's namespace.
fn project_object(source: &Object, from: &Scene, to: &Scene) -> Object {
    let mut obj = source.clone();
    if let Shape::Model(i) = obj.shape {
        obj.shape = Shape::Model(
            to.models
                .iter()
                .position(|m| m == &from.models[i])
                .unwrap_or(usize::MAX),
        );
    }
    if let Some(i) = obj.script_asset {
        obj.script_asset = Some(
            to.scripts
                .iter()
                .position(|s| s == &from.scripts[i])
                .unwrap_or(usize::MAX),
        );
    }
    obj
}

fn with_assets(source: &Object, from: &Scene, to: &mut Scene) -> Object {
    if let Shape::Model(i) = source.shape {
        slot(&mut to.models, &from.models[i]);
    }
    if let Some(i) = source.script_asset {
        slot(&mut to.scripts, &from.scripts[i]);
    }
    project_object(source, from, to)
}

impl Project {
    pub fn link_source(&self, name: &str, scene: &mut Scene) -> Result<(), String> {
        let template = self.prefabs.get(name).ok_or("Unknown prefab.")?;
        let nodes = template
            .scene
            .objects
            .iter()
            .map(|o| scene.object_index(o.id))
            .collect::<Result<Vec<_>, _>>()?;
        for index in nodes {
            let node = &mut scene.objects[index];
            node.prefab = Some(PrefabLink {
                overrides: Default::default(),
                name: name.into(),
                source: node.id,
            });
        }
        Ok(())
    }

    fn template(&self, link: &PrefabLink) -> Result<(Scene, usize), String> {
        let prefab = self.expand(
            self.prefabs
                .get(&link.name)
                .ok_or_else(|| format!("Unknown prefab '{}'.", link.name))?,
        )?;
        let i = prefab.object_index(link.source)?;
        Ok((prefab, i))
    }

    pub fn overrides(&self, scene: &Scene, id: u64) -> Result<Vec<Override>, String> {
        let obj = &scene.objects[scene.object_index(id)?];
        let link = obj
            .prefab
            .as_ref()
            .ok_or("Object is not a linked instance.")?;
        let stored = self.prefabs.get(&link.name).ok_or("Missing prefab.")?;
        let source = &stored.scene.objects[stored.scene.object_index(link.source)?];
        // Resolve only the attached assets when drawing the inspector.
        let mut projected = source.clone();
        if let Shape::Model(i) = source.shape {
            let model = &self.models[&stored.models[i]];
            projected.shape = Shape::Model(
                scene
                    .models
                    .iter()
                    .position(|m| m == model)
                    .unwrap_or(usize::MAX),
            );
        }
        if let Some(i) = source.script_asset {
            let script = &self.scripts[&stored.scripts[i]];
            projected.script_asset = Some(
                scene
                    .scripts
                    .iter()
                    .position(|s| s == script)
                    .unwrap_or(usize::MAX),
            );
        }
        let mut from = json(&projected)?;
        let mut to = json(obj)?;
        for key in ["id", "parent", "prefab"] {
            from.as_object_mut().unwrap().remove(key);
            to.as_object_mut().unwrap().remove(key);
        }
        if source.parent.is_none() {
            for key in ["position", "rotation"] {
                from.as_object_mut().unwrap().remove(key);
                to.as_object_mut().unwrap().remove(key);
            }
        }
        let mut differences = Vec::new();
        difference(&mut Vec::new(), Some(&from), Some(&to), &mut differences);
        for path in &link.overrides {
            if value_at(&from, path) == value_at(&to, path) && value_at(&from, path).is_some() {
                differences.push(Override {
                    path: path.clone(),
                    inherited: value_at(&from, path).cloned(),
                    local: value_at(&to, path).cloned(),
                });
            }
        }
        Ok(differences)
    }

    pub fn revert_property(
        &self,
        scene: &mut Scene,
        id: u64,
        path: &[String],
    ) -> Result<(), String> {
        if !self.overrides(scene, id)?.iter().any(|o| o.path == path) {
            return Err("No override for this property.".into());
        }
        let i = scene.object_index(id)?;
        let (template, src) = self.template(scene.objects[i].prefab.as_ref().unwrap())?;
        let mut draft = scene.clone();
        let source = json(&with_assets(&template.objects[src], &template, &mut draft))?;
        patch(&mut draft.objects[i], path, value_at(&source, path))?;
        draft.objects[i]
            .prefab
            .as_mut()
            .unwrap()
            .overrides
            .retain(|key| !key.starts_with(path));
        draft.validate()?;
        *scene = draft;
        Ok(())
    }

    /// Commit the active scene first, then change the template and all inheriting scene nodes atomically.
    pub fn apply_property(
        &mut self,
        active: &str,
        scene: &Scene,
        id: u64,
        path: &[String],
    ) -> Result<(), String> {
        if !self.overrides(scene, id)?.iter().any(|o| o.path == path) {
            return Err("No override for this property.".into());
        }
        let obj = &scene.objects[scene.object_index(id)?];
        let link = obj.prefab.as_ref().unwrap();
        let (before, index) = self.template(link)?;
        let mut after = before.clone();
        let edit = json(&with_assets(obj, scene, &mut after))?;
        patch(&mut after.objects[index], path, value_at(&edit, path))?;
        after.validate()?;
        let mut draft = self.clone();
        draft.update_scene(active, scene)?;
        let stored = draft.store(after.clone())?;
        draft.prefabs.insert(link.name.clone(), stored);
        draft.propagate_property(&link.name, before, after, index, path, Some((active, id)))?;
        draft.validate()?;
        *self = draft;
        Ok(())
    }

    pub(super) fn propagate_property(
        &mut self,
        name: &str,
        before: Scene,
        after: Scene,
        index: usize,
        path: &[String],
        applied: Option<(&str, u64)>,
    ) -> Result<(), String> {
        let mut pending = vec![(name.to_owned(), before, after, index)];
        while let Some((base, previous, updated, source_index)) = pending.pop() {
            let source = previous.objects[source_index].id;
            let owners: Vec<_> = self
                .prefabs
                .iter()
                .map(|(n, s)| (true, n, s))
                .chain(self.scenes.iter().map(|(n, s)| (false, n, s)))
                .filter(|(_, _, s)| {
                    s.scene.objects.iter().any(|node| {
                        node.prefab
                            .as_ref()
                            .is_some_and(|l| l.name == base && l.source == source)
                    })
                })
                .map(|(prefab, name, _)| (prefab, name.clone()))
                .collect();
            for (prefab, name) in owners {
                let mut current = if prefab {
                    self.expand(&self.prefabs[&name])?
                } else {
                    self.scene(&name)?
                };
                let original = current.clone();
                let old = json(&project_object(
                    &previous.objects[source_index],
                    &previous,
                    &current,
                ))?;
                let new = json(&with_assets(
                    &updated.objects[source_index],
                    &updated,
                    &mut current,
                ))?;
                for (i, node) in current.objects.iter_mut().enumerate() {
                    let local = json(node)?;
                    let Some(owner) = &mut node.prefab else {
                        continue;
                    };
                    if owner.name != base || owner.source != source {
                        continue;
                    }
                    if !prefab && applied == Some((name.as_str(), node.id)) {
                        owner.overrides.retain(|key| !key.starts_with(path));
                    } else if !owner
                        .overrides
                        .iter()
                        .any(|key| key.starts_with(path) || path.starts_with(key))
                    {
                        if value_at(&local, &path[..path.len() - 1]).is_some_and(Value::is_object)
                            && value_at(&local, path) == value_at(&old, path)
                        {
                            patch(node, path, value_at(&new, path))?;
                            if prefab && local != json(node)? {
                                let mut changed = original.clone();
                                changed.models = current.models.clone();
                                changed.scripts = current.scripts.clone();
                                changed.objects[i] = node.clone();
                                pending.push((name.clone(), original.clone(), changed, i));
                            }
                        } else if value_at(&local, path) == value_at(&new, path) {
                            owner.overrides.insert(path.to_vec());
                        }
                    }
                }
                if prefab {
                    let stored = self.store(current)?;
                    self.prefabs.insert(name, stored);
                } else {
                    self.update_scene(&name, &current)?;
                }
            }
        }
        Ok(())
    }
}

impl Project {
    /// Restore the direct children of a linked node, preserving surviving instances.
    pub fn revert_children(&self, scene: &mut Scene, parent: u64) -> Result<(), String> {
        let link = scene.objects[scene.object_index(parent)?]
            .prefab
            .clone()
            .ok_or("Select a linked object.")?;
        let (source, _) = self.template(&link)?;
        let mut draft = scene.clone();
        let wanted: Vec<_> = source
            .objects
            .iter()
            .filter(|o| o.parent == Some(link.source))
            .collect();
        let children: Vec<_> = draft
            .objects
            .iter()
            .filter(|o| o.parent == Some(parent))
            .cloned()
            .collect();
        for child in &children {
            if !child
                .prefab
                .as_ref()
                .is_some_and(|c| c.name == link.name && wanted.iter().any(|o| o.id == c.source))
            {
                draft.delete_object(child.id, true)?;
            }
        }
        for child in wanted {
            if !children.iter().any(|o| {
                o.prefab
                    .as_ref()
                    .is_some_and(|c| c.name == link.name && c.source == child.id)
            }) {
                copy_branch(&source, child.id, &mut draft, parent, Some(&link.name))?;
            }
        }
        draft.validate()?;
        *scene = draft;
        Ok(())
    }

    /// Publish additions and removals below this node to its template and its consumers.
    pub fn apply_children(
        &mut self,
        active: &str,
        scene: &Scene,
        parent: u64,
    ) -> Result<(), String> {
        let link = scene.objects[scene.object_index(parent)?]
            .prefab
            .clone()
            .ok_or("Select a linked object.")?;
        let (before, _) = self.template(&link)?;
        let mut draft = self.clone();
        let mut current = scene.clone();
        let mut after = before.clone();
        let local: Vec<_> = scene
            .objects
            .iter()
            .filter(|o| o.parent == Some(parent))
            .collect();
        let removed: Vec<_> = before
            .objects
            .iter()
            .filter(|o| {
                o.parent == Some(link.source)
                    && !local.iter().any(|c| {
                        c.prefab
                            .as_ref()
                            .is_some_and(|l| l.name == link.name && l.source == o.id)
                    })
            })
            .map(|o| o.id)
            .collect();
        for id in &removed {
            after.delete_object(*id, true)?;
        }
        let mut added = Vec::new();
        for child in local {
            if child.prefab.as_ref().is_some_and(|l| {
                l.name == link.name
                    && before
                        .objects
                        .iter()
                        .any(|o| o.id == l.source && o.parent == Some(link.source))
            }) {
                continue;
            }
            let mapping = copy_branch(scene, child.id, &mut after, link.source, None)?;
            added.push(mapping[&child.id]);
            for (old, new) in mapping {
                let i = current.object_index(old)?;
                current.objects[i].prefab = Some(PrefabLink {
                    name: link.name.clone(),
                    source: new,
                    overrides: Default::default(),
                });
            }
        }
        draft.update_scene(active, &current)?;
        let stored = draft.store(after.clone())?;
        draft.prefabs.insert(link.name.clone(), stored);
        draft.validate_prefab_graph()?;
        let mut pending = vec![(link.name, link.source, after, removed, added)];
        while let Some((base, source, template, removed, added)) = pending.pop() {
            let owners: Vec<_> = draft
                .prefabs
                .iter()
                .map(|(n, s)| (true, n, s))
                .chain(draft.scenes.iter().map(|(n, s)| (false, n, s)))
                .filter(|(_, _, s)| {
                    s.scene.objects.iter().any(|o| {
                        o.prefab
                            .as_ref()
                            .is_some_and(|l| l.name == base && l.source == source)
                    })
                })
                .map(|(p, n, _)| (p, n.clone()))
                .collect();
            for (prefab, name) in owners {
                let mut owner = if prefab {
                    draft.expand(&draft.prefabs[&name])?
                } else {
                    draft.scene(&name)?
                };
                let parents: Vec<_> = owner
                    .objects
                    .iter()
                    .filter(|o| {
                        o.prefab
                            .as_ref()
                            .is_some_and(|l| l.name == base && l.source == source)
                    })
                    .map(|o| o.id)
                    .collect();
                for id in parents {
                    if !prefab && name == active && id == parent {
                        continue;
                    }
                    let deleted: Vec<_> = owner
                        .objects
                        .iter()
                        .filter(|o| {
                            o.parent == Some(id)
                                && o.prefab
                                    .as_ref()
                                    .is_some_and(|l| l.name == base && removed.contains(&l.source))
                        })
                        .map(|o| o.id)
                        .collect();
                    for child in &deleted {
                        owner.delete_object(*child, true)?;
                    }
                    let mut created = Vec::new();
                    for child in &added {
                        let copied = copy_branch(&template, *child, &mut owner, id, Some(&base))?;
                        created.push(copied[child]);
                    }
                    if prefab && !(created.is_empty() && deleted.is_empty()) {
                        pending.push((name.clone(), id, owner.clone(), deleted, created));
                    }
                }
                if prefab {
                    let stored = draft.store(owner)?;
                    draft.prefabs.insert(name, stored);
                } else {
                    draft.update_scene(&name, &owner)?;
                }
            }
        }
        draft.validate()?;
        *self = draft;
        Ok(())
    }
}

fn copy_branch(
    source: &Scene,
    root: u64,
    dest: &mut Scene,
    parent: u64,
    prefab: Option<&str>,
) -> Result<BTreeMap<u64, u64>, String> {
    let mut ids = BTreeMap::new();
    for (index, _, _) in source.object_order() {
        let obj = &source.objects[index];
        let target = if obj.id == root {
            parent
        } else if let Some(id) = obj.parent.and_then(|p| ids.get(&p)) {
            *id
        } else {
            continue;
        };
        let mut copy = with_assets(obj, source, dest);
        copy.parent = Some(target);
        if let Some(name) = prefab {
            copy.prefab = Some(PrefabLink {
                name: name.into(),
                source: obj.id,
                overrides: Default::default(),
            });
        }
        ids.insert(obj.id, dest.add_object(copy)?);
    }
    Ok(ids)
}
