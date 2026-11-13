//! Models from glTF files in `assets/`, uploaded once and placed as often as
//! a mode needs them. Every asset is credited in `assets/CREDITS.md`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use glam::{Mat4, Vec3};
use viewport_lib::runners::ViewportInstance;
use viewport_lib::{MaterialId, MeshId, NodeId, TextureSlot};
use viewport_lib_io::TextureSource;
use viewport_lib_io::loaders::{gltf, jpeg, png};

/// `path` under the showcase's `assets/`.
pub fn asset(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("assets")
        .join(path)
}

/// Decode the image at `path` for `slot`, by its extension.
pub fn image(path: &Path, slot: TextureSlot) -> Option<viewport_lib::TextureData> {
    let decoded = match path.extension().and_then(|e| e.to_str()) {
        Some("png") => png::texture_from_path_for_slot(path, slot),
        _ => jpeg::texture_from_path_for_slot(path, slot),
    };
    decoded
        .map_err(|e| eprintln!("model: {}: {e}", path.display()))
        .ok()
}

/// One mesh of a model, with its material and where it sits in the model.
struct Piece {
    name: String,
    mesh: MeshId,
    material: MaterialId,
    transform: Mat4,
    /// The box round the mesh's vertices, in its own frame.
    lo: Vec3,
    hi: Vec3,
}

/// A model uploaded to the renderer, ready to place.
pub struct Model {
    pieces: Vec<Piece>,
}

impl Model {
    /// Upload the glTF file at `assets/<path>`. `None`, with the reason
    /// printed, when it cannot be read.
    pub fn load(
        instance: &mut ViewportInstance,
        device: &viewport_lib::gpu::Device,
        queue: &viewport_lib::gpu::Queue,
        path: &str,
    ) -> Option<Self> {
        let path = asset(path);
        let scene = gltf::scene_from_path(&path)
            .map_err(|e| eprintln!("model: cannot load {}: {e}", path.display()))
            .ok()?;
        let res = instance.resources_mut();
        let mut files = HashMap::new();
        let materials: Vec<_> = scene
            .materials
            .iter()
            .map(|m| {
                let material = m.to_material(|slot, source| {
                    // Images the loader decoded arrive as pixels; ones it
                    // left beside the file are decoded here, once per file
                    // and slot.
                    let data = match source {
                        TextureSource::Decoded(data) => data.clone(),
                        TextureSource::File(file) => {
                            let key = (file.clone(), slot as u32);
                            if let Some(id) = files.get(&key) {
                                return Some(*id);
                            }
                            let id = res.upload_texture(device, queue, image(file, slot)?).ok()?;
                            files.insert(key, id);
                            return Some(id);
                        }
                    };
                    res.upload_texture(device, queue, data)
                        .map_err(|e| eprintln!("model: {} texture: {e}", m.name))
                        .ok()
                });
                res.upload_material(material).expect("model material")
            })
            .collect();
        // A piece goes by the name of the node that holds it, which is the
        // name an artist gives a part; mesh names are often generated.
        let mut node_names = vec![None; scene.meshes.len()];
        for node in &scene.nodes {
            for &m in &node.meshes {
                if let Some(slot) = node_names.get_mut(m) {
                    *slot = node.name.clone();
                }
            }
        }
        let pieces = scene
            .meshes
            .iter()
            .zip(node_names)
            .filter_map(|(mesh, node_name)| {
                let material = materials[mesh.material_index?];
                let id = res.upload_mesh_data(device, &mesh.mesh).ok()?;
                let (lo, hi) = mesh.mesh.positions.iter().fold(
                    (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)),
                    |(lo, hi), p| (lo.min(Vec3::from(*p)), hi.max(Vec3::from(*p))),
                );
                Some(Piece {
                    name: node_name.unwrap_or_else(|| mesh.name.clone()),
                    mesh: id,
                    material,
                    transform: mesh.transform,
                    lo,
                    hi,
                })
            })
            .collect();
        Some(Self { pieces })
    }

    /// The box round the pieces whose names `keep` accepts, in the model's
    /// own frame. `None` when it accepts none.
    pub fn bounds(&self, keep: impl Fn(&str) -> bool) -> Option<(Vec3, Vec3)> {
        self.pieces
            .iter()
            .filter(|p| keep(&p.name))
            .map(|p| (p.transform, (p.lo, p.hi)))
            .fold(None, |acc, (t, (lo, hi))| {
                let corners = (0..8).map(|i| {
                    t.transform_point3(Vec3::new(
                        if i & 1 == 0 { lo.x } else { hi.x },
                        if i & 2 == 0 { lo.y } else { hi.y },
                        if i & 4 == 0 { lo.z } else { hi.z },
                    ))
                });
                let (mut a, mut b) = acc.unwrap_or((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)));
                for c in corners {
                    a = a.min(c);
                    b = b.max(c);
                }
                Some((a, b))
            })
    }

    /// The transform that fits the whole model into the box from `-1` to `1`
    /// on each axis, centred on the origin: so a model can stand in for a
    /// unit sphere that was placed and scaled.
    pub fn unit(&self) -> Mat4 {
        let (lo, hi) = self.bounds(|_| true).unwrap_or((-Vec3::ONE, Vec3::ONE));
        let half = ((hi - lo) * 0.5).max(Vec3::splat(1.0e-4));
        Mat4::from_scale(half.recip()) * Mat4::from_translation(-(lo + hi) * 0.5)
    }

    /// As [`unit`](Self::unit), but first turned so the model's longest side
    /// lies along `size`'s longest axis and its shortest along the shortest:
    /// a flat rock asked to stand tall stands on its end rather than being
    /// stretched.
    pub fn unit_along(&self, size: Vec3) -> Mat4 {
        let (lo, hi) = self.bounds(|_| true).unwrap_or((-Vec3::ONE, Vec3::ONE));
        let order = |v: Vec3| {
            let mut axes = [0usize, 1, 2];
            axes.sort_by(|&a, &b| v[a].total_cmp(&v[b]));
            axes
        };
        let (from, to) = (order(hi - lo), order(size));
        // Each of the model's axes onto the size's axis of the same rank.
        let mut columns = [Vec3::ZERO; 3];
        for rank in 0..3 {
            columns[from[rank]] = Vec3::AXES[to[rank]];
        }
        let mut turn = glam::Mat3::from_cols(columns[0], columns[1], columns[2]);
        // A swap of two axes is a mirror; flipping one back makes it a turn,
        // so the faces still face out.
        if turn.determinant() < 0.0 {
            turn = turn * glam::Mat3::from_diagonal(Vec3::new(1.0, 1.0, -1.0));
        }
        Mat4::from_mat3(turn) * self.unit()
    }

    /// Place a copy of the pieces whose names `keep` accepts, at `model`.
    pub fn add_some(
        &self,
        instance: &mut ViewportInstance,
        model: Mat4,
        keep: impl Fn(&str) -> bool,
    ) -> Placed {
        let scene = instance.scene_mut();
        let parts = self
            .pieces
            .iter()
            .filter(|p| keep(&p.name))
            .map(|p| {
                let node = scene.add(Some(p.mesh), model * p.transform, p.material);
                (node, p.transform)
            })
            .collect();
        Placed { parts }
    }

    /// Place a copy of the whole model at `model`.
    pub fn add(&self, instance: &mut ViewportInstance, model: Mat4) -> Placed {
        self.add_some(instance, model, |_| true)
    }
}

/// A placed copy of a model: its nodes, each with where it sits in the model.
pub struct Placed {
    parts: Vec<(NodeId, Mat4)>,
}

impl Placed {
    /// Move the copy to `model`.
    pub fn place(&self, instance: &mut ViewportInstance, model: Mat4) {
        let scene = instance.scene_mut();
        for (node, local) in &self.parts {
            scene.set_local_transform(*node, model * *local);
        }
    }

    pub fn set_visible(&self, instance: &mut ViewportInstance, visible: bool) {
        let scene = instance.scene_mut();
        for (node, _) in &self.parts {
            scene.set_visible(*node, visible);
        }
    }
}
