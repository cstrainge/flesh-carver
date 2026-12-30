//! Creatures as binary glTF files, which Godot and most other engines read by themselves.

use std::io::{self, Write};

use flesh_kernel::{Move, Quat, Vec3};
use glam::{Mat4, Vec2};
use serde_json::{Value, json};

use crate::{
    Kind, Model, Moves, Shape,
    bake::{Tangents, file},
    fbx::{NORMAL_STEP, WAY_STEP, faces_of, placed, rounded, shapes_of, used_kinds},
    maps::HashMap,
};

/// What tells our files from those of other tools.
pub const GENERATOR: &str = "Flesh Carver";

const FLOAT: u32 = 5126;
const SHORT: u32 = 5123;
const WHOLE: u32 = 5125;
/// What a part of the file is for: the points of a mesh, or its triangles.
const POINTS: u32 = 34962;
const TRIANGLES: u32 = 34963;

/// Writes one version of a creature as a `.glb`: its triangles, its skeleton with weights, its
/// shapes and its moves. glTF is in meters with y up, and has no levels of detail. `model` is
/// [made for engines](Model::for_engine). If its textures are in a folder next to the file, its
/// materials show them.
pub fn write_glb(
    model: &Model,
    version: usize,
    textures: Option<&str>,
    mut to: impl Write,
) -> io::Result<()> {
    let mut file = File {
        scale: model.size.scale,
        ..File::default()
    };
    let scene = file.scene(model, version, textures);
    let mut text = serde_json::to_vec(&scene)?;
    // Both parts end at a multiple of 4.
    text.resize(text.len().next_multiple_of(4), b' ');
    let bytes = &mut file.bytes;
    bytes.resize(bytes.len().next_multiple_of(4), 0);
    let size = 12 + 8 + text.len() + 8 + bytes.len();
    let number = |size: usize| {
        let size = u32::try_from(size);
        size.map_err(|_| io::Error::other("it is too large for a .glb file"))
    };
    to.write_all(b"glTF")?;
    to.write_all(&2u32.to_le_bytes())?;
    to.write_all(&number(size)?.to_le_bytes())?;
    for (kind, part) in [(b"JSON", &text), (b"BIN\0", bytes)] {
        to.write_all(&number(part.len())?.to_le_bytes())?;
        to.write_all(kind)?;
        to.write_all(part)?;
    }
    to.flush()
}

#[derive(Default)]
struct File {
    scale: f32,
    bytes: Vec<u8>,
    /// Where things are in the bytes.
    views: Vec<Value>,
    /// What those are.
    lists: Vec<Value>,
}

/// The part of a mesh that is made of one thing. Its points are split where the texture or the
/// light has a seam.
#[derive(Default)]
struct Part {
    points: Vec<u32>,
    normals: Vec<Vec3>,
    tangents: Vec<[f32; 4]>,
    places: Vec<Vec2>,
    triangles: Vec<u32>,
}

impl Part {
    fn new(shape: &Shape, tangents: &Tangents, is_in: impl Fn(usize) -> bool) -> Self {
        let mut part = Self::default();
        let mut names = HashMap::default();
        for (k, quad) in shape.mesh.quads.iter().enumerate() {
            if !is_in(k) {
                continue;
            }
            let corners = [0, 1, 2, 3].map(|corner| {
                let normal = shape.normal(k, corner).normalize_or(Vec3::Y);
                let place = shape.uvs[k][corner];
                let (way, hand) = tangents.corners[k][corner];
                // Corners that meet differ by rounding at most.
                let name = (
                    quad[corner],
                    (place * 65536.0).round().as_ivec2(),
                    (normal * 1024.0).round().as_ivec3(),
                    hand < 0.0,
                );
                *names.entry(name).or_insert_with(|| {
                    let way = way.reject_from_normalized(normal);
                    let way = way.normalize_or(normal.any_orthonormal_vector());
                    part.points.push(quad[corner]);
                    part.normals.push(normal);
                    part.tangents.push([way.x, way.y, way.z, hand.signum()]);
                    // The top of a picture is at 0.
                    part.places.push(Vec2::new(place.x, 1.0 - place.y));
                    part.points.len() as u32 - 1
                })
            });
            // Cut like the textures were painted.
            let [a, b, c, d] = corners;
            part.triangles.extend([a, b, c, a, c, d]);
        }
        part
    }
}

impl File {
    fn view(&mut self, target: Option<u32>, bytes: impl Iterator<Item = u8>) -> usize {
        self.bytes.resize(self.bytes.len().next_multiple_of(4), 0);
        let start = self.bytes.len();
        self.bytes.extend(bytes);
        let mut view = json!({
            "buffer": 0,
            "byteOffset": start,
            "byteLength": self.bytes.len() - start,
        });
        if let Some(target) = target {
            view["target"] = target.into();
        }
        self.views.push(view);
        self.views.len() - 1
    }

    fn list(&mut self, list: Value) -> usize {
        self.lists.push(list);
        self.lists.len() - 1
    }

    fn numbers<const N: usize>(&mut self, target: Option<u32>, all: &[[f32; N]]) -> usize {
        let bytes = all.iter().flatten().flat_map(|v| v.to_le_bytes());
        let view = self.view(target, bytes);
        self.list(json!({
            "bufferView": view,
            "componentType": FLOAT,
            "count": all.len(),
            "type": kind_of(N),
        }))
    }

    fn vectors(&mut self, target: Option<u32>, all: &[Vec3]) -> usize {
        let all: Vec<_> = all.iter().map(Vec3::to_array).collect();
        let list = self.numbers(target, &all);
        let [low, high] = bounds(all.iter().copied());
        self.lists[list]["min"] = json!(low);
        self.lists[list]["max"] = json!(high);
        list
    }

    /// When the frames of a clip are, in seconds.
    fn times(&mut self, frames: u32) -> usize {
        let all: Vec<_> = (0..=frames)
            .map(|frame| [frame as f32 / Move::RATE])
            .collect();
        let list = self.numbers(None, &all);
        let [low, high] = bounds(all.into_iter());
        self.lists[list]["min"] = json!(low);
        self.lists[list]["max"] = json!(high);
        list
    }

    /// A list that is 0 but for a few places, which are in order.
    fn sparse(&mut self, count: usize, some: &[(u32, Vec3)]) -> usize {
        // There has to be one.
        let some = if some.is_empty() {
            &[(0, Vec3::ZERO)]
        } else {
            some
        };
        let which = self.view(None, some.iter().flat_map(|(i, _)| i.to_le_bytes()));
        let values = some.iter().flat_map(|(_, v)| v.to_array());
        let values = self.view(None, values.flat_map(f32::to_le_bytes));
        let zero = (some.len() < count).then_some([0.0; 3]);
        let [low, high] = bounds(some.iter().map(|(_, v)| v.to_array()).chain(zero));
        self.list(json!({
            "componentType": FLOAT,
            "count": count,
            "type": "VEC3",
            "min": low,
            "max": high,
            "sparse": {
                "count": some.len(),
                "indices": { "bufferView": which, "componentType": WHOLE },
                "values": { "bufferView": values },
            },
        }))
    }

    fn scene(&mut self, model: &Model, version: usize, textures: Option<&str>) -> Value {
        // The ground comes first, then every joint, then the meshes.
        let mut nodes = vec![json!({ "name": model.root_name() })];
        for joint in &model.joints {
            let (mut at, mut turn) = (joint.position, joint.turn);
            if let Some(parent) = joint.parent {
                let parent = &model.joints[parent];
                let back = parent.turn.inverse();
                (at, turn) = (back * (at - parent.position), back * turn);
            }
            nodes.push(json!({
                "name": joint.name,
                "translation": (at * self.scale).to_array(),
                "rotation": turn.normalize().to_array(),
            }));
        }
        let mut below = vec![Vec::new(); nodes.len()];
        for (i, joint) in model.joints.iter().enumerate() {
            below[joint.parent.map_or(0, |parent| parent + 1)].push(i + 1);
        }
        for (node, below) in nodes.iter_mut().zip(below) {
            if !below.is_empty() {
                node["children"] = below.into();
            }
        }
        let binds = (0..model.joints.len()).map(|i| placed(model, i, self.scale).inverse());
        let binds = std::iter::once(Mat4::IDENTITY).chain(binds);
        let binds: Vec<_> = binds.map(|bind| bind.to_cols_array()).collect();
        let skin = json!({
            "inverseBindMatrices": self.numbers(None, &binds),
            "joints": (0..nodes.len()).collect::<Vec<_>>(),
            "skeleton": 0,
        });

        let used: Vec<Kind> = used_kinds(model).collect();
        let mut tops = vec![0];
        let mut meshes = Vec::new();
        for index in 0..model.pieces.len() {
            let mesh = self.mesh(model, index, version, &used);
            tops.push(nodes.len());
            nodes.push(json!({ "name": mesh["name"], "mesh": meshes.len(), "skin": 0 }));
            meshes.push(mesh);
        }
        let clips: Vec<_> = model
            .clips
            .iter()
            .map(|clip| self.clip(model, clip, nodes.len() - meshes.len()))
            .collect();

        let mut images = Vec::new();
        let materials = used
            .iter()
            .map(|kind| material(*kind, textures, &mut images));
        let materials: Vec<_> = materials.collect();
        let mut scene = json!({
            "asset": { "version": "2.0", "generator": GENERATOR },
            "scene": 0,
            "scenes": [{ "name": model.name, "nodes": tops }],
            "nodes": nodes,
            "skins": [skin],
            "meshes": meshes,
            "materials": materials,
            "bufferViews": self.views,
            "accessors": self.lists,
            "buffers": [{ "byteLength": self.bytes.len().next_multiple_of(4) }],
        });
        // Lists may not be empty.
        if !clips.is_empty() {
            scene["animations"] = clips.into();
        }
        if !images.is_empty() {
            let textures = (0..images.len()).map(|i| json!({ "source": i, "sampler": 0 }));
            scene["textures"] = textures.collect();
            scene["images"] = images.into();
            // Smooth from near and far.
            scene["samplers"] = json!([{ "magFilter": 9729, "minFilter": 9987 }]);
        }
        scene
    }

    fn mesh(&mut self, model: &Model, index: usize, version: usize, used: &[Kind]) -> Value {
        let piece = &model.pieces[index];
        let shape = &piece.versions[version];
        let kinds = shape.kinds(piece.kind);
        let tangents = Tangents::new(shape);
        let shapes = shapes_of(model, index).chain(faces_of(model, index));
        let shapes: Vec<(&str, &Moves)> = shapes
            .map(|(_, name, versions)| (name, &versions[version]))
            .collect();
        let mut parts = Vec::new();
        for (material, kind) in used.iter().enumerate() {
            let part = Part::new(shape, &tangents, |quad| kinds[quad] == *kind);
            if part.points.is_empty() {
                continue;
            }
            let points = part.points.iter();
            let points: Vec<_> = points
                .map(|i| shape.mesh.points[*i as usize] * self.scale)
                .collect();
            let mut joints = Vec::new();
            let mut shares = Vec::new();
            for i in &part.points {
                let mut on = [0u16; 4];
                let mut by = [0.0; 4];
                for (k, (joint, share)) in shape.weights[*i as usize].iter().take(4).enumerate() {
                    (on[k], by[k]) = (*joint as u16 + 1, *share);
                }
                let sum: f32 = by.iter().sum();
                joints.push(on);
                shares.push(if sum > 0.0 {
                    by.map(|share| share / sum)
                } else {
                    [1.0, 0.0, 0.0, 0.0]
                });
            }
            let on = joints
                .iter()
                .flatten()
                .flat_map(|joint| joint.to_le_bytes());
            let on = self.view(Some(POINTS), on);
            let places: Vec<_> = part.places.iter().map(Vec2::to_array).collect();
            let triangles = part.triangles.iter().flat_map(|i| i.to_le_bytes());
            let triangles = self.view(Some(TRIANGLES), triangles);
            let mut one = json!({
                "attributes": {
                    "POSITION": self.vectors(Some(POINTS), &points),
                    "NORMAL": self.vectors(Some(POINTS), &part.normals),
                    "TANGENT": self.numbers(Some(POINTS), &part.tangents),
                    "TEXCOORD_0": self.numbers(Some(POINTS), &places),
                    "JOINTS_0": self.list(json!({
                        "bufferView": on,
                        "componentType": SHORT,
                        "count": joints.len(),
                        "type": "VEC4",
                    })),
                    "WEIGHTS_0": self.numbers(Some(POINTS), &shares),
                },
                "indices": self.list(json!({
                    "bufferView": triangles,
                    "componentType": WHOLE,
                    "count": part.triangles.len(),
                    "type": "SCALAR",
                })),
                "material": material,
            });
            if !shapes.is_empty() {
                let targets = shapes.iter().map(|(_, moves)| self.target(&part, moves));
                one["targets"] = targets.collect();
            }
            parts.push(one);
        }
        let called = match model.pieces.len() {
            1 => model.name.clone(),
            _ => format!("{}_{}", model.name, piece.name),
        };
        let mut mesh = json!({ "name": called, "primitives": parts });
        if !shapes.is_empty() {
            mesh["weights"] = vec![0.0; shapes.len()].into();
            let names: Vec<&str> = shapes.iter().map(|(name, _)| *name).collect();
            mesh["extras"] = json!({ "targetNames": names });
        }
        mesh
    }

    /// What a shape does to a part.
    fn target(&mut self, part: &Part, moves: &Moves) -> Value {
        let ways = rounded(moves.iter().map(|(_, way, _)| *way), WAY_STEP);
        let normals = rounded(moves.iter().map(|(.., normal)| *normal), NORMAL_STEP);
        let own = moves
            .iter()
            .map(|(i, ..)| *i)
            .zip(ways.into_iter().zip(normals));
        let own: HashMap<u32, (Vec3, Vec3)> = own.collect();
        let moved = part.points.iter().enumerate();
        let moved = moved.filter_map(|(k, i)| Some((k as u32, *own.get(i)?)));
        let moved: Vec<_> = moved.collect();
        let ways: Vec<_> = moved
            .iter()
            .map(|(k, (way, _))| (*k, *way * self.scale))
            .collect();
        let normals: Vec<_> = moved.iter().map(|(k, (_, normal))| (*k, *normal)).collect();
        json!({
            "POSITION": self.sparse(part.points.len(), &ways),
            "NORMAL": self.sparse(part.points.len(), &normals),
        })
    }

    /// A move, with a key for every frame. The meshes start at the node `first`.
    fn clip(&mut self, model: &Model, clip: &crate::Clip, first: usize) -> Value {
        let times = self.times(clip.frames);
        let mut samplers = Vec::new();
        let mut channels = Vec::new();
        let mut play = |node: usize, path: &str, values: usize| {
            channels.push(json!({
                "sampler": samplers.len(),
                "target": { "node": node, "path": path },
            }));
            samplers.push(json!({ "input": times, "output": values }));
        };
        for track in &clip.tracks {
            let turns: Vec<_> = near(&track.turns).map(|turn| turn.to_array()).collect();
            play(track.joint + 1, "rotation", self.numbers(None, &turns));
            if !track.places.is_empty() {
                let places = track.places.iter().map(|at| (*at * self.scale).to_array());
                let places: Vec<_> = places.collect();
                play(track.joint + 1, "translation", self.numbers(None, &places));
            }
        }
        for index in 0..model.pieces.len() {
            let own = |all: &[(usize, Vec<f32>)], which: usize| {
                let mut all = all.iter();
                all.find(|(other, _)| *other == which)
                    .map(|(_, strengths)| strengths.clone())
            };
            let bends = shapes_of(model, index).map(|(which, ..)| own(&clip.bends, which));
            let faces = faces_of(model, index).map(|(which, ..)| own(&clip.faces, which));
            let strengths: Vec<_> = bends.chain(faces).collect();
            if strengths.iter().all(Option::is_none) {
                continue;
            }
            // All shapes of a mesh have to be in one list.
            let frames = 0..=clip.frames as usize;
            let all = frames.flat_map(|frame| {
                let strengths = strengths.iter();
                strengths.map(move |own| [own.as_ref().map_or(0.0, |own| own[frame])])
            });
            let all: Vec<_> = all.collect();
            play(first + index, "weights", self.numbers(None, &all));
        }
        // A still move is a move too, but the format has no room for one without channels.
        if channels.is_empty() {
            let still = vec![[0.0, 0.0, 0.0, 1.0]; clip.frames as usize + 1];
            channels.push(json!({ "sampler": 0, "target": { "node": 0, "path": "rotation" } }));
            samplers.push(json!({ "input": times, "output": self.numbers(None, &still) }));
        }
        json!({
            "name": clip.name,
            "samplers": samplers,
            "channels": channels,
            "extras": { "loops": clip.loops },
        })
    }
}

/// The same turns, each written the way that is nearer to the last one.
fn near(turns: &[Quat]) -> impl Iterator<Item = Quat> {
    turns.iter().scan(Quat::IDENTITY, |last, turn| {
        let turn = turn.normalize();
        *last = if last.dot(turn) < 0.0 { -turn } else { turn };
        Some(*last)
    })
}

fn kind_of(parts: usize) -> &'static str {
    match parts {
        1 => "SCALAR",
        2 => "VEC2",
        3 => "VEC3",
        4 => "VEC4",
        _ => "MAT4",
    }
}

fn bounds<const N: usize>(all: impl Iterator<Item = [f32; N]>) -> [[f32; N]; 2] {
    let start = [[f32::INFINITY; N], [f32::NEG_INFINITY; N]];
    all.fold(start, |[low, high], one| {
        [
            std::array::from_fn(|k| low[k].min(one[k])),
            std::array::from_fn(|k| high[k].max(one[k])),
        ]
    })
}

/// `images` are the files that all materials show.
fn material(kind: Kind, textures: Option<&str>, images: &mut Vec<Value>) -> Value {
    let (name, color, rough) = match kind {
        Kind::Skin => ("flesh", [0.45, 0.13, 0.11, 1.0], 0.5),
        Kind::Plate => ("bone", [0.8, 0.74, 0.62, 1.0], 0.5),
        Kind::Eye => ("eye", [0.85, 0.78, 0.55, 1.0], 0.1),
        Kind::Tooth => ("tooth", [0.85, 0.8, 0.68, 1.0], 0.3),
        Kind::Hair => ("hair", [0.2, 0.14, 0.1, 1.0], 0.6),
    };
    let Some(folder) = textures else {
        return json!({
            "name": name,
            "pbrMetallicRoughness": {
                "baseColorFactor": color,
                "metallicFactor": 0.0,
                "roughnessFactor": rough,
            },
        });
    };
    let mut image = |shows: &str| {
        let path = format!("{folder}/{}", file(kind, shows));
        images.push(json!({ "uri": address(&path) }));
        json!({ "index": images.len() - 1 })
    };
    // Hair has no picture for this.
    let surface = (kind != Kind::Hair).then(|| image("orm"));
    let mut material = json!({
        "name": name,
        "pbrMetallicRoughness": { "baseColorTexture": image("color") },
    });
    if let Some(surface) = surface {
        material["pbrMetallicRoughness"]["metallicRoughnessTexture"] = surface.clone();
        material["occlusionTexture"] = surface;
    } else {
        material["pbrMetallicRoughness"]["metallicFactor"] = 0.0.into();
        material["pbrMetallicRoughness"]["roughnessFactor"] = rough.into();
    }
    if matches!(kind, Kind::Skin | Kind::Plate | Kind::Hair) {
        material["normalTexture"] = image("normal");
    }
    if kind == Kind::Hair {
        // The format takes this from the color, so that picture has to be see-through too.
        material["alphaMode"] = "MASK".into();
        material["doubleSided"] = true.into();
    }
    if kind == Kind::Skin {
        // The format has nothing for light under the skin. Our add-ons look for this.
        let path = format!("{folder}/{}", file(kind, "subsurface"));
        material["extras"] = json!({ "subsurface": path });
    }
    material
}

/// A path as the format wants it, where few signs may stay as they are.
fn address(path: &str) -> String {
    let mut all = String::new();
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~/".contains(&byte) {
            all.push(byte.into());
        } else {
            all += &format!("%{byte:02X}");
        }
    }
    all
}
