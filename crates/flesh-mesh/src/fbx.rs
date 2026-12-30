use std::io::{self, Seek, Write};

use fbxcel::{
    low::{FbxVersion, v7400::ArrayAttributeEncoding},
    writer::v7400::binary::{Error, FbxFooter, Writer},
};
use glam::{EulerRot, Mat4, Quat, Vec3};

use crate::{Clip, Kind, Model, Moves, Piece, Shape, Size, bake::file};

/// FBX files are in centimeters, unless somebody wants something else.
const UNIT: f32 = 0.01;
/// What FBX counts time in, for a second.
const SECOND: i64 = 46_186_158_000;
/// How long each joint bends and comes back in the clip, and how many keys that takes.
const BENDING: f64 = 1.0;
const KEYS: usize = 12;
/// What shapes are rounded to: a micrometer on a person, and far less than a degree.
pub(crate) const WAY_STEP: f32 = 1.0 / (1 << 20) as f32;
pub(crate) const NORMAL_STEP: f32 = 1.0 / (1 << 12) as f32;

enum Value<'a> {
    Bool(bool),
    Int(i32),
    Long(i64),
    Double(f64),
    Text(&'a str),
    Raw(&'a [u8]),
    Ints(Vec<i32>),
    Longs(Vec<i64>),
    Floats(Vec<f32>),
    Doubles(Vec<f64>),
}
use Value::{Bool, Double, Doubles, Floats, Int, Ints, Long, Longs, Raw, Text};

/// Autodesk's reader, which Unreal has too, takes no file unless these three belong together.
/// They are the same in every file, so that the same creature gives the same bytes.
const FILE_ID: [u8; 16] = [
    0x28, 0xb3, 0x2a, 0xeb, 0xb6, 0x24, 0xcc, 0xc2, 0xbf, 0xc8, 0xb0, 0x2a, 0xa9, 0x2b, 0xfc, 0xf1,
];
const CREATED: &str = "1970-01-01 10:00:00:000";
/// How the footer starts.
const SEAL: [u8; 16] = [
    0xfa, 0xbc, 0xab, 0x09, 0xd0, 0xc8, 0xd4, 0x66, 0xb1, 0x76, 0xfb, 0x83, 0x1c, 0xf7, 0x26, 0x7e,
];

/// Writes a creature as a binary FBX file: its quads, its skeleton with weights, and all
/// its versions in groups that game engines switch between by distance. If its textures are
/// in a folder next to the file, its materials show them.
pub fn write_fbx(model: &Model, textures: Option<&str>, to: impl Write + Seek) -> io::Result<()> {
    let scene = Scene::new(to, model.size, false);
    finished(scene.and_then(|scene| scene.write(model, textures)))
}

/// The same, so that it can be dropped into Unreal with nothing to set: a single mesh that
/// stands on a root bone, with the axes that Unreal has. Everything in it is named after the
/// creature, because Unreal puts all creatures of a folder next to each other. `model` is
/// [made for that](Model::for_unreal), and so are the [names](unreal_file) of its textures.
pub fn write_unreal_fbx(
    model: &Model,
    textures: Option<&str>,
    to: impl Write + Seek,
) -> io::Result<()> {
    let scene = Scene::new(to, model.size, true);
    finished(scene.and_then(|scene| scene.write(model, textures)))
}

/// The same for Unity, which has y up and wants the materials without textures: our plugin there
/// makes them. `model` is [made for engines](Model::for_engine).
pub fn write_unity_fbx(model: &Model, to: impl Write + Seek) -> io::Result<()> {
    let scene = Scene::new(to, model.size, false).map(|scene| Scene {
        is_game: true,
        ..scene
    });
    finished(scene.and_then(|scene| scene.write(model, None)))
}

/// What a texture is called in Unreal.
pub fn unreal_file(creature: &str, file: &str) -> String {
    format!("{}_{file}", plain(creature))
}

/// A name that Unreal takes as it is.
pub fn plain(name: &str) -> String {
    name.replace(|c: char| !c.is_alphanumeric(), "_")
}

fn finished(written: Result<(), Error>) -> io::Result<()> {
    written.map_err(|error| match error {
        Error::Io(error) => error,
        error => io::Error::other(error.to_string()),
    })
}

struct Scene<W: Write + Seek> {
    to: Writer<W>,
    last_id: i64,
    /// Which object belongs to which.
    links: Vec<(i64, i64)>,
    /// Which object drives which property of another.
    drives: Vec<(i64, i64, &'static str)>,
    /// The strength of each bend, for every version of the pieces that it shapes.
    channels: Vec<Vec<i64>>,
    /// The same for each expression.
    faces: Vec<Vec<i64>>,
    /// How many units of the file a meter of the model is.
    scale: f32,
    /// In meters.
    unit: f32,
    is_unreal: bool,
    /// Whether it is for a game engine, Unreal or another one. They get a bone on the ground, and
    /// only the moves of the artist.
    is_game: bool,
    /// The bone on the ground, if there is one.
    root: Option<i64>,
}

impl<W: Write + Seek> Scene<W> {
    fn new(to: W, size: Size, is_unreal: bool) -> Result<Self, Error> {
        let unit = size.unit.unwrap_or(UNIT);
        Ok(Self {
            scale: size.scale / unit,
            unit,
            is_unreal,
            is_game: is_unreal,
            root: None,
            to: Writer::new(to, FbxVersion::V7_4)?,
            last_id: 1_000_000,
            links: Vec::new(),
            drives: Vec::new(),
            channels: vec![],
            faces: vec![],
        })
    }

    fn id(&mut self) -> i64 {
        self.last_id += 1;
        self.last_id
    }

    /// Starts a node, which must be closed.
    fn open(&mut self, name: &str, values: &[Value]) -> Result<(), Error> {
        let mut to = self.to.new_node(name)?;
        for value in values {
            match value {
                Bool(v) => to.append_bool(*v)?,
                Int(v) => to.append_i32(*v)?,
                Long(v) => to.append_i64(*v)?,
                Double(v) => to.append_f64(*v)?,
                Text(v) => to.append_string_direct(v)?,
                Raw(v) => to.append_binary_direct(v)?,
                Ints(v) => to.append_arr_i32_from_iter(packed(v.len()), v.iter().copied())?,
                Longs(v) => to.append_arr_i64_from_iter(packed(v.len()), v.iter().copied())?,
                Floats(v) => to.append_arr_f32_from_iter(packed(v.len()), v.iter().copied())?,
                Doubles(v) => to.append_arr_f64_from_iter(packed(v.len()), v.iter().copied())?,
            }
        }
        Ok(())
    }

    fn close(&mut self) -> Result<(), Error> {
        self.to.close_node()
    }

    fn node(&mut self, name: &str, values: &[Value]) -> Result<(), Error> {
        self.open(name, values)?;
        self.close()
    }

    fn property(&mut self, name: &str, kinds: [&str; 3], values: Vec<Value>) -> Result<(), Error> {
        let mut all = vec![Text(name), Text(kinds[0]), Text(kinds[1]), Text(kinds[2])];
        all.extend(values);
        self.node("P", &all)
    }

    fn integer(&mut self, name: &str, value: i32) -> Result<(), Error> {
        self.property(name, ["int", "Integer", ""], vec![Int(value)])
    }

    /// Starts an object, which must be closed, and returns what others call it by.
    fn object(&mut self, class: &str, name: &str, kind: [&str; 2]) -> Result<i64, Error> {
        let id = self.id();
        let name = format!("{name}\0\u{1}{}", kind[0]);
        self.open(class, &[Long(id), Text(&name), Text(kind[1])])?;
        Ok(id)
    }

    fn write(mut self, model: &Model, textures: Option<&str>) -> Result<(), Error> {
        self.header(model, textures.is_some())?;
        self.open("Objects", &[])?;
        let looks = [
            ("flesh", [0.45, 0.13, 0.11]),
            ("bone", [0.8, 0.74, 0.62]),
            ("eye", [0.85, 0.78, 0.55]),
            ("tooth", [0.85, 0.8, 0.68]),
            ("hair", [0.2, 0.14, 0.1]),
        ];
        let mut materials = Vec::new();
        // Most creatures have none of the last one.
        for (name, color) in looks.into_iter().take(material_count(model)) {
            materials.push(self.material(&self.called(model, name), color)?);
        }
        if let Some(folder) = textures {
            for kind in used_kinds(model) {
                let material = materials[kind as usize];
                let is_unreal = self.is_unreal;
                let file = |shows| match is_unreal {
                    true => unreal_file(&model.name, &file(kind, shows)),
                    false => file(kind, shows),
                };
                let (color, normal) = (file("color"), file("normal"));
                self.texture(folder, &color, material, "DiffuseColor")?;
                if matches!(kind, Kind::Skin | Kind::Plate | Kind::Hair) {
                    self.texture(folder, &normal, material, "NormalMap")?;
                }
                if kind == Kind::Hair {
                    self.texture(folder, &file("opacity"), material, "TransparentColor")?;
                }
            }
        }
        let joints = self.skeleton(model)?;
        let mut meshes = Vec::new();
        self.channels = vec![Vec::new(); model.bends.len()];
        self.faces = vec![Vec::new(); model.faces.len()];
        for index in 0..model.pieces.len() {
            meshes.extend(self.piece(model, index, &joints, &materials)?);
        }
        self.bind_pose(model, &joints, &meshes)?;
        if self.shows_off(model) {
            self.clip(model, &joints)?;
        }
        for clip in &model.clips {
            // Unreal puts the name of the file in front, unless there is just one. That one it
            // calls `Anim`, whatever we say.
            let name = match self.is_unreal {
                true => format!("_{}", plain(&clip.name)),
                false => clip.name.clone(),
            };
            self.play(clip, &name, &joints)?;
        }
        self.close()?;

        self.open("Connections", &[])?;
        for (from, to) in std::mem::take(&mut self.links) {
            self.node("C", &[Text("OO"), Long(from), Long(to)])?;
        }
        for (from, to, property) in std::mem::take(&mut self.drives) {
            self.node("C", &[Text("OP"), Long(from), Long(to), Text(property)])?;
        }
        self.close()?;
        let footer = FbxFooter {
            unknown1: Some(&SEAL),
            ..FbxFooter::default()
        };
        self.to.finalize_and_flush(&footer)?;
        Ok(())
    }

    /// What to call something of this creature.
    fn called(&self, model: &Model, name: &str) -> String {
        match self.is_unreal {
            true => unreal_file(&model.name, &plain(name)),
            false => name.to_owned(),
        }
    }

    /// Whether there is a clip that bends every joint. A game has no use for it.
    fn shows_off(&self, model: &Model) -> bool {
        !self.is_game && clip_length(model) > 0
    }

    fn header(&mut self, model: &Model, is_painted: bool) -> Result<(), Error> {
        self.open("FBXHeaderExtension", &[])?;
        self.node("FBXHeaderVersion", &[Int(1003)])?;
        self.node("FBXVersion", &[Int(7400)])?;
        self.node("Creator", &[Text("FleshCarver")])?;
        self.close()?;
        self.node("FileId", &[Raw(&FILE_ID)])?;
        self.node("CreationTime", &[Text(CREATED)])?;
        self.node("Creator", &[Text("FleshCarver")])?;

        self.open("GlobalSettings", &[])?;
        self.node("Version", &[Int(1000)])?;
        self.open("Properties70", &[])?;
        // y is up and the creature faces z, with its left at x. For Unreal z is up and it faces
        // away from y.
        let (up, front, faces) = if self.is_unreal {
            (2, 1, -1)
        } else {
            (1, 2, 1)
        };
        for (name, value) in [
            ("UpAxis", up),
            ("UpAxisSign", 1),
            ("FrontAxis", front),
            ("FrontAxisSign", faces),
            ("CoordAxis", 0),
            ("CoordAxisSign", 1),
            ("OriginalUpAxis", up),
            ("OriginalUpAxisSign", 1),
        ] {
            self.integer(name, value)?;
        }
        // 30 frames a second, as moves have.
        const THIRTY: i32 = 6;
        self.property("TimeMode", ["enum", "", ""], vec![Int(THIRTY)])?;
        let centimeters = (f64::from(self.unit) * 1e4).round() / 100.0;
        for name in ["UnitScaleFactor", "OriginalUnitScaleFactor"] {
            self.property(name, ["double", "Number", ""], vec![Double(centimeters)])?;
        }
        self.close()?;
        self.close()?;

        self.open("Documents", &[])?;
        self.node("Count", &[Int(1)])?;
        let id = self.id();
        self.open("Document", &[Long(id), Text(""), Text("Scene")])?;
        self.node("RootNode", &[Long(0)])?;
        self.close()?;
        self.close()?;
        self.node("References", &[])?;

        let versions = model.pieces.iter().map(|piece| piece.versions.len());
        let shapes: usize = versions.sum();
        let clusters = shapes * model.joints.len();
        let pieces = model.pieces.iter().enumerate();
        let of_piece = |(i, piece): (usize, &Piece)| {
            let bends = shapes_of(model, i).count();
            let shapes = bends + faces_of(model, i).count();
            let counts = [shapes, usize::from(shapes > 0), bends];
            counts.map(|count| count * piece.versions.len())
        };
        let shaped = pieces.map(of_piece);
        let [targets, blends, played] =
            shaped.fold([0; 3], |all, more| [0, 1, 2].map(|i| all[i] + more[i]));
        let is_shifted = |bend: &&crate::Bend| bend.shifts.iter().any(|by| *by != Vec3::ZERO);
        let shifted = model.bends.iter().filter(is_shifted);
        let shifted = shifted.flat_map(|bend| bend.joints.iter().copied());
        let shifted = shifted.collect::<std::collections::BTreeSet<usize>>().len();
        let shows_off = usize::from(self.shows_off(model));
        let bending = shows_off * (bending_joints(model).len() + shifted);
        let played = shows_off * played;
        let clips = shows_off + model.clips.len();
        let joints = model.joints.len() + usize::from(self.is_game);
        let shapes_in = |has: &dyn Fn(usize) -> bool| -> usize {
            let pieces = model.pieces.iter().enumerate();
            let pieces = pieces.filter(|(i, _)| has(*i));
            pieces.map(|(_, piece)| piece.versions.len()).sum()
        };
        let mut tracks = 0;
        let mut shown = 0;
        for clip in &model.clips {
            let places = clip.tracks.iter().filter(|track| !track.places.is_empty());
            tracks += clip.tracks.len() + places.count();
            for (bend, _) in &clip.bends {
                shown += shapes_in(&|i| shapes_of(model, i).any(|(which, ..)| which == *bend));
            }
            for (face, _) in &clip.faces {
                shown += shapes_in(&|i| faces_of(model, i).any(|(which, ..)| which == *face));
            }
        }
        let pictures = used_kinds(model).map(|kind| match kind {
            Kind::Skin | Kind::Plate => 2,
            Kind::Eye | Kind::Tooth => 1,
            Kind::Hair => 3,
        });
        let pictures = pictures.sum::<usize>() * usize::from(is_painted);
        let counts = [
            ("Texture", pictures),
            ("Video", pictures),
            ("GlobalSettings", 1),
            ("Model", shapes + joints + model.pieces.len()),
            ("Geometry", shapes + targets),
            ("Material", material_count(model)),
            ("NodeAttribute", joints + model.pieces.len()),
            ("Deformer", shapes + clusters + blends + targets),
            ("Pose", 1),
            ("AnimationStack", clips),
            ("AnimationLayer", clips),
            ("AnimationCurveNode", bending + played + tracks + shown),
            ("AnimationCurve", 3 * (bending + tracks) + played + shown),
        ];
        self.open("Definitions", &[])?;
        self.node("Version", &[Int(100)])?;
        self.node(
            "Count",
            &[Int(counts.iter().map(|(_, count)| *count as i32).sum())],
        )?;
        for (class, count) in counts {
            self.open("ObjectType", &[Text(class)])?;
            self.node("Count", &[Int(count as i32)])?;
            self.close()?;
        }
        self.close()
    }

    fn material(&mut self, name: &str, color: [f64; 3]) -> Result<i64, Error> {
        let id = self.object("Material", name, ["Material", ""])?;
        self.node("Version", &[Int(102)])?;
        self.node("ShadingModel", &[Text("phong")])?;
        self.node("MultiLayer", &[Int(0)])?;
        self.open("Properties70", &[])?;
        let color = color.map(Double).into();
        self.property("DiffuseColor", ["Color", "", "A"], color)?;
        self.close()?;
        self.close()?;
        Ok(id)
    }

    /// A picture from a file that sets a property of a material.
    fn texture(
        &mut self,
        folder: &str,
        file: &str,
        material: i64,
        property: &'static str,
    ) -> Result<(), Error> {
        let path = format!("{folder}/{file}");
        let name = file.trim_end_matches(".png");
        let video = self.object("Video", name, ["Video", "Clip"])?;
        self.node("Type", &[Text("Clip")])?;
        self.open("Properties70", &[])?;
        self.property("Path", ["KString", "XRefUrl", ""], vec![Text(&path)])?;
        self.close()?;
        self.node("UseMipMap", &[Int(0)])?;
        self.node("Filename", &[Text(&path)])?;
        self.node("RelativeFilename", &[Text(&path)])?;
        self.close()?;
        let texture = self.object("Texture", name, ["Texture", ""])?;
        self.node("Type", &[Text("TextureVideoClip")])?;
        self.node("Version", &[Int(202)])?;
        self.node("TextureName", &[Text(&format!("{name}\0\u{1}Texture"))])?;
        self.open("Properties70", &[])?;
        self.property("UVSet", ["KString", "", ""], vec![Text("UVMap")])?;
        self.property("UseMaterial", ["bool", "", ""], vec![Int(1)])?;
        self.close()?;
        self.node("Media", &[Text(&format!("{name}\0\u{1}Video"))])?;
        self.node("FileName", &[Text(&path)])?;
        self.node("RelativeFilename", &[Text(&path)])?;
        self.node("Texture_Alpha_Source", &[Text("None")])?;
        self.close()?;
        self.links.push((video, texture));
        self.drives.push((texture, material, property));
        Ok(())
    }

    /// An object with a place in the scene.
    fn model(
        &mut self,
        name: &str,
        kind: &str,
        at: Vec3,
        turn: Quat,
        shows: bool,
    ) -> Result<i64, Error> {
        let id = self.object("Model", name, ["Model", kind])?;
        self.node("Version", &[Int(232)])?;
        self.open("Properties70", &[])?;
        let at = (at * self.scale)
            .to_array()
            .map(|v| Double(v.into()))
            .into();
        self.property("Lcl Translation", ["Lcl Translation", "", "A"], at)?;
        let turns = euler(turn, None)
            .to_array()
            .map(|v| Double(v.into()))
            .into();
        self.property("Lcl Rotation", ["Lcl Rotation", "", "A"], turns)?;
        self.integer("DefaultAttributeIndex", 0)?;
        if !shows {
            self.property("Visibility", ["Visibility", "", "A"], vec![Double(0.0)])?;
        }
        // How a joint passes on its size, which no tool may guess.
        self.property("InheritType", ["enum", "", ""], vec![Int(1)])?;
        self.close()?;
        self.node("Shading", &[Bool(true)])?;
        self.node("Culling", &[Text("CullingOff")])?;
        self.close()?;
        Ok(id)
    }

    fn skeleton(&mut self, model: &Model) -> Result<Vec<i64>, Error> {
        let mut joints = Vec::new();
        // Games move a creature by a bone on the ground between its feet.
        let mut root = 0;
        if self.is_game {
            root = self.limb(model.root_name(), Vec3::ZERO, Quat::IDENTITY, 0)?;
            self.root = Some(root);
        }
        for joint in &model.joints {
            let (mut at, mut turn, mut over) = (joint.position, joint.turn, root);
            if let Some(i) = joint.parent {
                let parent = &model.joints[i];
                let back = parent.turn.inverse();
                (at, turn, over) = (back * (at - parent.position), back * turn, joints[i]);
            }
            joints.push(self.limb(&joint.name, at, turn, over)?);
        }
        Ok(joints)
    }

    fn limb(&mut self, name: &str, at: Vec3, turn: Quat, over: i64) -> Result<i64, Error> {
        let attribute = self.object("NodeAttribute", name, ["NodeAttribute", "LimbNode"])?;
        self.node("TypeFlags", &[Text("Skeleton")])?;
        self.close()?;
        let id = self.model(name, "LimbNode", at, turn, true)?;
        self.links.extend([(id, over), (attribute, id)]);
        Ok(id)
    }

    /// Writes all versions of a piece and returns their models.
    fn piece(
        &mut self,
        model: &Model,
        index: usize,
        joints: &[i64],
        materials: &[i64],
    ) -> Result<Vec<i64>, Error> {
        let piece = &model.pieces[index];
        let attribute = self.object("NodeAttribute", &piece.name, ["NodeAttribute", "LodGroup"])?;
        self.node("TypeFlags", &[Text("LodGroup")])?;
        self.close()?;
        let group = match self.is_game {
            true => plain(&model.name),
            false => format!("{}_{}", model.name, piece.name),
        };
        let id = self.model(&group, "LodGroup", Vec3::ZERO, Quat::IDENTITY, true)?;
        self.links.extend([(id, 0), (attribute, id)]);

        // Every version has the same ones in the same order, also if a light one lost its teeth.
        let mut kinds: Vec<Kind> = Vec::new();
        for kind in piece
            .versions
            .iter()
            .flat_map(|shape| shape.kinds(piece.kind))
        {
            if !kinds.contains(&kind) {
                kinds.push(kind);
            }
        }
        // The group goes into the bind pose as well, or that lacks what the meshes hang from.
        let mut meshes = vec![id];
        for (i, shape) in piece.versions.iter().enumerate() {
            // Unreal wants the number first, and warns about anything else.
            let name = match self.is_unreal {
                true => format!("LOD{i}_{group}"),
                false => format!("{group}_LOD{i}"),
            };
            // Tools that know nothing of versions would show all of them in one place.
            let mesh = self.model(
                &name,
                "Mesh",
                Vec3::ZERO,
                Quat::IDENTITY,
                i == 0 || self.is_game,
            )?;
            let geometry = self.geometry(&name, shape, piece.kind, &kinds)?;
            let skin = self.object("Deformer", &name, ["Deformer", "Skin"])?;
            self.node("Version", &[Int(101)])?;
            self.node("Link_DeformAcuracy", &[Double(50.0)])?;
            self.close()?;
            self.links
                .extend([(mesh, id), (geometry, mesh), (skin, geometry)]);
            let materials = kinds.iter().map(|kind| (materials[*kind as usize], mesh));
            self.links.extend(materials);
            if shapes_of(model, index).next().is_some() || faces_of(model, index).next().is_some() {
                let shapes = self.object("Deformer", &name, ["Deformer", "BlendShape"])?;
                self.node("Version", &[Int(100)])?;
                self.close()?;
                self.links.push((shapes, geometry));
                for (which, name, versions) in shapes_of(model, index) {
                    let channel = self.bend(name, &versions[i])?;
                    self.links.push((channel, shapes));
                    self.channels[which].push(channel);
                }
                for (which, name, versions) in faces_of(model, index) {
                    let channel = self.bend(name, &versions[i])?;
                    self.links.push((channel, shapes));
                    self.faces[which].push(channel);
                }
            }
            // The first piece knows every joint, and the others only those that move them. With
            // hundreds of pieces, all the rest would fill most of the file.
            let is_moved = |joint: usize| {
                let mut shares = shape.weights.iter().flatten();
                shares.any(|(other, _)| *other == joint)
            };
            for (which, joint) in joints.iter().enumerate() {
                if index > 0 && !is_moved(which) {
                    continue;
                }
                let cluster = self.cluster(model, which, shape)?;
                self.links.extend([(cluster, skin), (*joint, cluster)]);
            }
            meshes.push(mesh);
        }
        Ok(meshes)
    }

    fn geometry(
        &mut self,
        name: &str,
        shape: &Shape,
        own: Kind,
        kinds: &[Kind],
    ) -> Result<i64, Error> {
        let id = self.object("Geometry", name, ["Geometry", "Mesh"])?;
        self.node("GeometryVersion", &[Int(124)])?;
        self.node(
            "Vertices",
            &[Doubles(numbers(&shape.mesh.points, self.scale))],
        )?;
        // The last corner of a face is marked by turning over all its bits.
        let corners = shape.mesh.quads.iter().flat_map(|q| {
            let [a, b, c, d] = q.map(|i| i as i32);
            [a, b, c, !d]
        });
        self.node("PolygonVertexIndex", &[Ints(corners.collect())])?;

        self.open("LayerElementNormal", &[Int(0)])?;
        self.node("Version", &[Int(101)])?;
        self.node("Name", &[Text("")])?;
        self.node("MappingInformationType", &[Text("ByPolygonVertex")])?;
        self.node("ReferenceInformationType", &[Text("Direct")])?;
        let normals = (0..shape.mesh.quads.len())
            .flat_map(|quad| (0..4).map(move |corner| shape.normal(quad, corner)));
        self.node(
            "Normals",
            &[Doubles(numbers(&normals.collect::<Vec<_>>(), 1.0))],
        )?;
        self.close()?;

        let (places, corners) = shape.places();
        self.open("LayerElementUV", &[Int(0)])?;
        self.node("Version", &[Int(101)])?;
        self.node("Name", &[Text("UVMap")])?;
        self.node("MappingInformationType", &[Text("ByPolygonVertex")])?;
        self.node("ReferenceInformationType", &[Text("IndexToDirect")])?;
        let numbers = places.iter().flat_map(|p| [p.x.into(), p.y.into()]);
        self.node("UV", &[Doubles(numbers.collect())])?;
        let corners = corners.into_iter().map(|i| i as i32);
        self.node("UVIndex", &[Ints(corners.collect())])?;
        self.close()?;

        if !shape.depths.is_empty() {
            self.open("LayerElementUV", &[Int(1)])?;
            self.node("Version", &[Int(101)])?;
            self.node("Name", &[Text("Depth")])?;
            self.node("MappingInformationType", &[Text("ByPolygonVertex")])?;
            self.node("ReferenceInformationType", &[Text("IndexToDirect")])?;
            let depths = shape.depths.iter().map(|depths| *depths * self.scale);
            let depths = depths.flat_map(|p| [p.x.into(), p.y.into()]);
            self.node("UV", &[Doubles(depths.collect())])?;
            let corners = shape.mesh.quads.iter().flatten().map(|i| *i as i32);
            self.node("UVIndex", &[Ints(corners.collect())])?;
            self.close()?;
        }

        self.open("LayerElementMaterial", &[Int(0)])?;
        self.node("Version", &[Int(101)])?;
        self.node("Name", &[Text("")])?;
        let is_one = kinds.len() == 1;
        let mapping = if is_one { "AllSame" } else { "ByPolygon" };
        self.node("MappingInformationType", &[Text(mapping)])?;
        self.node("ReferenceInformationType", &[Text("IndexToDirect")])?;
        let used = shape.kinds(own).into_iter();
        let place = |kind| kinds.iter().position(|k| *k == kind).unwrap_or(0) as i32;
        let used = used.map(place).take(if is_one { 1 } else { usize::MAX });
        self.node("Materials", &[Ints(used.collect())])?;
        self.close()?;

        // All of it is smooth. Unreal works out normals from this and warns if it is not here.
        self.open("LayerElementSmoothing", &[Int(0)])?;
        self.node("Version", &[Int(102)])?;
        self.node("Name", &[Text("")])?;
        self.node("MappingInformationType", &[Text("ByPolygon")])?;
        self.node("ReferenceInformationType", &[Text("Direct")])?;
        self.node("Smoothing", &[Ints(vec![1; shape.mesh.quads.len()])])?;
        self.close()?;

        self.open("Layer", &[Int(0)])?;
        self.node("Version", &[Int(100)])?;
        for kind in [
            "LayerElementNormal",
            "LayerElementUV",
            "LayerElementMaterial",
            "LayerElementSmoothing",
        ] {
            self.open("LayerElement", &[])?;
            self.node("Type", &[Text(kind)])?;
            self.node("TypedIndex", &[Int(0)])?;
            self.close()?;
        }
        self.close()?;
        if !shape.depths.is_empty() {
            self.open("Layer", &[Int(1)])?;
            self.node("Version", &[Int(100)])?;
            self.open("LayerElement", &[])?;
            self.node("Type", &[Text("LayerElementUV")])?;
            self.node("TypedIndex", &[Int(1)])?;
            self.close()?;
            self.close()?;
        }
        self.close()?;
        Ok(id)
    }

    /// A shape that is added to one version of a piece, with its strength.
    fn bend(&mut self, name: &str, moves: &Moves) -> Result<i64, Error> {
        let ways = rounded(moves.iter().map(|(_, way, _)| *way), WAY_STEP);
        let normals = rounded(moves.iter().map(|(.., normal)| *normal), NORMAL_STEP);
        let shape = self.object("Geometry", name, ["Geometry", "Shape"])?;
        self.node("Version", &[Int(100)])?;
        let points = moves.iter().map(|(i, ..)| *i as i32).collect();
        self.node("Indexes", &[Ints(points)])?;
        self.node("Vertices", &[Doubles(numbers(&ways, self.scale))])?;
        self.node("Normals", &[Doubles(numbers(&normals, 1.0))])?;
        self.close()?;
        let channel = self.object("Deformer", name, ["SubDeformer", "BlendShapeChannel"])?;
        self.node("Version", &[Int(100)])?;
        self.node("DeformPercent", &[Double(0.0)])?;
        self.node("FullWeights", &[Doubles(vec![100.0])])?;
        self.open("Properties70", &[])?;
        self.property("DeformPercent", ["Number", "", "A"], vec![Double(0.0)])?;
        self.close()?;
        self.close()?;
        self.links.push((shape, channel));
        Ok(channel)
    }

    /// Bends one joint after the other and adds its shapes, to show how they go together.
    /// Then all eyes blink, and in the end the limbs that can wring do.
    fn clip(&mut self, model: &Model, joints: &[i64]) -> Result<(), Error> {
        let end = SECOND * clip_length(model) as i64;
        let layer = self.layer("Bend every joint", end)?;
        let time = |which: usize, key: usize| {
            let at = which as f64 + BENDING * key as f64 / KEYS as f64;
            (at * SECOND as f64) as i64
        };
        // Up and down again, starting and ending slowly.
        let strength = |key: usize| {
            let turn = std::f32::consts::TAU * key as f32 / KEYS as f32;
            0.5 - 0.5 * turn.cos()
        };
        for (which, channels) in self.channels.clone().into_iter().enumerate() {
            let keys = (0..=KEYS).map(|key| (time(which, key), 100.0 * strength(key)));
            let keys: Vec<_> = keys.collect();
            self.strengthen(layer, &channels, &keys)?;
        }
        for joint in bending_joints(model) {
            let here = &model.joints[joint];
            let back = here
                .parent
                .map(|parent| model.joints[parent].turn.inverse());
            let back = back.unwrap_or_default();
            let mut turns: Vec<(i64, Vec3)> = Vec::new();
            let mut places: Vec<(i64, Vec3)> = Vec::new();
            let start = here.parent.map_or(Vec3::ZERO, |parent| {
                let parent = &model.joints[parent];
                parent.turn.inverse() * (here.position - parent.position)
            });
            let bends = model.bends.iter().enumerate().flat_map(|(which, bend)| {
                let moved = bend.joints.iter().zip(&bend.shifts);
                moved.map(move |(other, shift)| (which, *other, bend.turn, *shift))
            });
            let blink = model.blink.iter();
            let blink = blink.map(|(lid, turn)| (model.bends.len(), *lid, *turn, Vec3::ZERO));
            let first = model.bends.len() + usize::from(!model.blink.is_empty());
            let twists = model.twists.iter().zip(first..).flat_map(|(twist, which)| {
                let along = twist.along.iter().copied();
                let all = std::iter::once((twist.joint, 1.0)).chain(along);
                all.map(move |(other, share)| {
                    let turn = Quat::IDENTITY.slerp(twist.turn, share);
                    (which, other, turn, Vec3::ZERO)
                })
            });
            let moves = bends
                .chain(blink)
                .chain(twists)
                .filter(|(_, other, ..)| *other == joint);
            for (which, _, turn, shift) in moves {
                for key in 0..=KEYS {
                    let bent = Quat::IDENTITY.slerp(turn, strength(key)) * here.turn;
                    let last = turns.last().map(|(_, angles)| *angles);
                    let angles = euler(back * bent, last);
                    if turns.last().is_none_or(|(at, _)| *at < time(which, key)) {
                        turns.push((time(which, key), angles));
                        let place = start + back * shift * strength(key);
                        places.push((time(which, key), place * self.scale));
                    }
                }
            }
            self.track(layer, joints[joint], ["R", "Lcl Rotation"], &turns)?;
            if places.iter().any(|(_, place)| *place != places[0].1) {
                self.track(layer, joints[joint], ["T", "Lcl Translation"], &places)?;
            }
        }
        Ok(())
    }

    /// A move of the creature as a clip of its own, with a key for every frame.
    fn play(&mut self, clip: &Clip, name: &str, joints: &[i64]) -> Result<(), Error> {
        let time = |frame: usize| {
            let seconds = frame as f64 / f64::from(flesh_kernel::Move::RATE);
            (seconds * SECOND as f64).round() as i64
        };
        let layer = self.layer(name, time(clip.frames as usize))?;
        for track in &clip.tracks {
            let mut turns: Vec<(i64, Vec3)> = Vec::new();
            for (frame, turn) in track.turns.iter().enumerate() {
                let last = turns.last().map(|(_, angles)| *angles);
                turns.push((time(frame), euler(*turn, last)));
            }
            let joint = joints[track.joint];
            self.track(layer, joint, ["R", "Lcl Rotation"], &turns)?;
            if !track.places.is_empty() {
                let places = track.places.iter().enumerate();
                let places = places.map(|(frame, at)| (time(frame), *at * self.scale));
                let places: Vec<_> = places.collect();
                self.track(layer, joint, ["T", "Lcl Translation"], &places)?;
            }
        }
        let keys = |strengths: &[f32]| -> Vec<(i64, f32)> {
            let strengths = strengths.iter().enumerate();
            let keys = strengths.map(|(frame, share)| (time(frame), 100.0 * share));
            keys.collect()
        };
        for (which, strengths) in &clip.bends {
            self.strengthen(layer, &self.channels[*which].clone(), &keys(strengths))?;
        }
        for (which, strengths) in &clip.faces {
            self.strengthen(layer, &self.faces[*which].clone(), &keys(strengths))?;
        }
        Ok(())
    }

    /// Starts a clip, and returns where its curves go.
    fn layer(&mut self, name: &str, end: i64) -> Result<i64, Error> {
        let stack = self.object("AnimationStack", name, ["AnimStack", ""])?;
        self.open("Properties70", &[])?;
        for (property, time) in [
            ("LocalStart", 0),
            ("LocalStop", end),
            ("ReferenceStart", 0),
            ("ReferenceStop", end),
        ] {
            self.property(property, ["KTime", "Time", ""], vec![Long(time)])?;
        }
        self.close()?;
        self.close()?;
        let layer = self.object("AnimationLayer", name, ["AnimLayer", ""])?;
        // It counts in full, which goes without saying. But an object with nothing in it gets
        // no end mark, and Unreal then drops the whole clip without a word.
        self.open("Properties70", &[])?;
        self.property("Weight", ["Number", "", "A"], vec![Double(100.0)])?;
        self.close()?;
        self.close()?;
        self.links.push((layer, stack));
        Ok(layer)
    }

    /// How strong some shapes are over time, in percent.
    fn strengthen(
        &mut self,
        layer: i64,
        channels: &[i64],
        keys: &[(i64, f32)],
    ) -> Result<(), Error> {
        for channel in channels {
            let node = self.object("AnimationCurveNode", "DeformPercent", ["AnimCurveNode", ""])?;
            self.open("Properties70", &[])?;
            self.property("d|DeformPercent", ["Number", "", "A"], vec![Double(0.0)])?;
            self.close()?;
            self.close()?;
            self.links.push((node, layer));
            self.drives.push((node, *channel, "DeformPercent"));
            let curve = self.curve(keys)?;
            self.drives.push((curve, node, "d|DeformPercent"));
        }
        Ok(())
    }

    /// How a joint turns or moves over time.
    fn track(
        &mut self,
        layer: i64,
        joint: i64,
        [name, property]: [&'static str; 2],
        keys: &[(i64, Vec3)],
    ) -> Result<(), Error> {
        let node = self.object("AnimationCurveNode", name, ["AnimCurveNode", ""])?;
        self.open("Properties70", &[])?;
        let axes = ["d|X", "d|Y", "d|Z"];
        for (axis, value) in axes.iter().zip(keys[0].1.to_array()) {
            self.property(axis, ["Number", "", "A"], vec![Double(value.into())])?;
        }
        self.close()?;
        self.close()?;
        self.links.push((node, layer));
        self.drives.push((node, joint, property));
        for (i, axis) in axes.into_iter().enumerate() {
            let keys: Vec<_> = keys.iter().map(|(at, value)| (*at, value[i])).collect();
            let curve = self.curve(&keys)?;
            self.drives.push((curve, node, axis));
        }
        Ok(())
    }

    fn curve(&mut self, keys: &[(i64, f32)]) -> Result<i64, Error> {
        // Straight lines between the keys.
        const LINEAR: i32 = 4;
        let id = self.object("AnimationCurve", "", ["AnimCurve", ""])?;
        self.node("Default", &[Double(keys[0].1.into())])?;
        self.node("KeyVer", &[Int(4009)])?;
        self.node("KeyTime", &[Longs(keys.iter().map(|key| key.0).collect())])?;
        self.node(
            "KeyValueFloat",
            &[Floats(keys.iter().map(|key| key.1).collect())],
        )?;
        self.node("KeyAttrFlags", &[Ints(vec![LINEAR])])?;
        self.node("KeyAttrDataFloat", &[Floats(vec![0.0; 4])])?;
        self.node("KeyAttrRefCount", &[Ints(vec![keys.len() as i32])])?;
        self.close()?;
        Ok(id)
    }

    /// The points that one joint moves.
    fn cluster(&mut self, model: &Model, joint: usize, shape: &Shape) -> Result<i64, Error> {
        let moved = shape.weights.iter().enumerate().filter_map(|(i, shares)| {
            let (_, share) = shares.iter().find(|(other, _)| *other == joint)?;
            Some((i as i32, f64::from(*share)))
        });
        let (points, shares): (Vec<i32>, Vec<f64>) = moved.unzip();
        let bind = placed(model, joint, self.scale);
        let id = self.object(
            "Deformer",
            &model.joints[joint].name,
            ["SubDeformer", "Cluster"],
        )?;
        self.node("Version", &[Int(100)])?;
        self.node("UserData", &[Text(""), Text("")])?;
        if !points.is_empty() {
            self.node("Indexes", &[Ints(points)])?;
            self.node("Weights", &[Doubles(shares)])?;
        }
        self.node("Transform", &[matrix(bind.inverse())])?;
        self.node("TransformLink", &[matrix(bind)])?;
        self.close()?;
        Ok(id)
    }

    fn bind_pose(&mut self, model: &Model, joints: &[i64], meshes: &[i64]) -> Result<(), Error> {
        let root = self.root;
        self.object("Pose", &model.name, ["Pose", "BindPose"])?;
        self.node("Type", &[Text("BindPose")])?;
        self.node("Version", &[Int(100)])?;
        self.node(
            "NbPoseNodes",
            &[Int(
                (joints.len() + meshes.len() + self.root.iter().len()) as i32
            )],
        )?;
        let meshes = meshes.iter().chain(&root).map(|id| (*id, Mat4::IDENTITY));
        let scale = self.scale;
        let joints = joints
            .iter()
            .enumerate()
            .map(|(i, id)| (*id, placed(model, i, scale)));
        for (id, place) in meshes.chain(joints) {
            self.open("PoseNode", &[])?;
            self.node("Node", &[Long(id)])?;
            self.node("Matrix", &[matrix(place)])?;
            self.close()?;
        }
        self.close()
    }
}

/// Turns around x, y and z in degrees, as near to the last ones as they can be.
fn euler(turn: Quat, last: Option<Vec3>) -> Vec3 {
    let (z, y, x) = turn.to_euler(EulerRot::ZYX);
    let angles = Vec3::new(x, y, z).map(f32::to_degrees);
    let Some(last) = last else {
        return angles;
    };
    let near = |angles: Vec3| angles - ((angles - last) / 360.0).round() * 360.0;
    // The same turn, the other way around.
    let other = Vec3::new(angles.x + 180.0, 180.0 - angles.y, angles.z + 180.0);
    let [a, b] = [near(angles), near(other)];
    if a.distance_squared(last) <= b.distance_squared(last) {
        a
    } else {
        b
    }
}

fn material_count(model: &Model) -> usize {
    4 + usize::from(used_kinds(model).any(|kind| kind == Kind::Hair))
}

pub(crate) fn used_kinds(model: &Model) -> impl Iterator<Item = Kind> {
    let all = [Kind::Skin, Kind::Plate, Kind::Eye, Kind::Tooth, Kind::Hair].into_iter();
    let is_used = |kind: Kind| {
        let mut pieces = model.pieces.iter();
        pieces.any(|piece| {
            let mut parts = piece.versions.iter().flat_map(|shape| &shape.kinds);
            piece.kind == kind || parts.any(|(_, part)| *part == kind)
        })
    };
    all.filter(move |kind| is_used(*kind))
}

/// The shapes of a piece: which bend each belongs to, its name, and what it does with every
/// version.
pub(crate) fn shapes_of(
    model: &Model,
    piece: usize,
) -> impl Iterator<Item = (usize, &str, &[Moves])> {
    let bends = model.bends.iter().enumerate();
    bends.filter_map(move |(which, bend)| {
        let versions = match model.pieces[piece].is_body() {
            true => Some(&bend.moves).filter(|moves| !moves.is_empty())?,
            false => &bend.plates.iter().find(|(plate, _)| *plate == piece)?.1,
        };
        Some((which, bend.name.as_str(), versions.as_slice()))
    })
}

/// The expressions that move a piece, with what they do to every version. The clip that bends
/// every joint leaves them alone.
pub(crate) fn faces_of(
    model: &Model,
    piece: usize,
) -> impl Iterator<Item = (usize, &str, &[Moves])> {
    let faces = model.faces.iter().enumerate();
    faces.filter_map(move |(which, face)| {
        let (_, versions) = face.moves.iter().find(|(own, _)| *own == piece)?;
        Some((which, face.name.as_str(), versions.as_slice()))
    })
}

/// How many moves the clip shows, one each second.
fn clip_length(model: &Model) -> usize {
    model.bends.len() + usize::from(!model.blink.is_empty()) + model.twists.len()
}

/// The joints that turn in the clip.
fn bending_joints(model: &Model) -> std::collections::BTreeSet<usize> {
    let bends = model
        .bends
        .iter()
        .flat_map(|bend| bend.joints.iter().copied());
    let twists = model.twists.iter();
    let twists = twists.flat_map(|twist| {
        let along = twist.along.iter().map(|(joint, _)| *joint);
        std::iter::once(twist.joint).chain(along)
    });
    let blink = model.blink.iter().map(|lid| lid.0);
    bends.chain(blink).chain(twists).collect()
}

/// Where a joint is, in units of the file.
pub(crate) fn placed(model: &Model, joint: usize, scale: f32) -> Mat4 {
    let joint = &model.joints[joint];
    Mat4::from_rotation_translation(joint.turn, joint.position * scale)
}

fn matrix(matrix: Mat4) -> Value<'static> {
    Doubles(matrix.to_cols_array().map(f64::from).into())
}

/// Short lists would only get longer.
fn packed(count: usize) -> Option<ArrayAttributeEncoding> {
    (count > 32).then_some(ArrayAttributeEncoding::Zlib)
}

/// Rounds to what can be seen, which makes for many zeros that take no room in the file.
pub(crate) fn rounded(values: impl Iterator<Item = Vec3>, step: f32) -> Vec<Vec3> {
    values.map(|v| (v / step).round() * step).collect()
}

fn numbers(points: &[Vec3], scale: f32) -> Vec<f64> {
    points
        .iter()
        .flat_map(|p| (*p * scale).to_array().map(f64::from))
        .collect()
}
