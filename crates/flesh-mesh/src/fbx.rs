use std::io::{self, Seek, Write};

use fbxcel::{
    low::FbxVersion,
    writer::v7400::binary::{Error, FbxFooter, Writer},
};
use glam::{EulerRot, Mat4, Quat, Vec3};

use crate::{Model, Piece, Shape};

/// FBX files are in centimeters.
const SCALE: f32 = 100.0;

enum Value<'a> {
    Bool(bool),
    Int(i32),
    Long(i64),
    Double(f64),
    Text(&'a str),
    Ints(Vec<i32>),
    Doubles(Vec<f64>),
}
use Value::{Bool, Double, Doubles, Int, Ints, Long, Text};

/// Writes a creature as a binary FBX file: its quads, its skeleton with weights, and all
/// its versions in groups that game engines switch between by distance.
pub fn write_fbx(model: &Model, to: impl Write + Seek) -> io::Result<()> {
    let written = Scene::new(to).and_then(|scene| scene.write(model));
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
}

impl<W: Write + Seek> Scene<W> {
    fn new(to: W) -> Result<Self, Error> {
        Ok(Self {
            to: Writer::new(to, FbxVersion::V7_4)?,
            last_id: 1_000_000,
            links: Vec::new(),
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
                Ints(v) => to.append_arr_i32_from_iter(None, v.iter().copied())?,
                Doubles(v) => to.append_arr_f64_from_iter(None, v.iter().copied())?,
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

    fn write(mut self, model: &Model) -> Result<(), Error> {
        self.header(model)?;
        self.open("Objects", &[])?;
        let materials = [
            self.material("flesh", [0.45, 0.13, 0.11])?,
            self.material("bone", [0.8, 0.74, 0.62])?,
        ];
        let joints = self.skeleton(model)?;
        let mut meshes = Vec::new();
        for piece in &model.pieces {
            meshes.extend(self.piece(
                model,
                piece,
                &joints,
                materials[usize::from(piece.is_plate)],
            )?);
        }
        self.bind_pose(model, &joints, &meshes)?;
        self.close()?;

        self.open("Connections", &[])?;
        for (from, to) in std::mem::take(&mut self.links) {
            self.node("C", &[Text("OO"), Long(from), Long(to)])?;
        }
        self.close()?;
        self.to.finalize_and_flush(&FbxFooter::default())?;
        Ok(())
    }

    fn header(&mut self, model: &Model) -> Result<(), Error> {
        self.open("FBXHeaderExtension", &[])?;
        self.node("FBXHeaderVersion", &[Int(1003)])?;
        self.node("FBXVersion", &[Int(7400)])?;
        self.node("Creator", &[Text("FleshCarver")])?;
        self.close()?;
        self.node("Creator", &[Text("FleshCarver")])?;

        self.open("GlobalSettings", &[])?;
        self.node("Version", &[Int(1000)])?;
        self.open("Properties70", &[])?;
        // y is up and the creature faces z, with its left at x.
        for (name, value) in [
            ("UpAxis", 1),
            ("UpAxisSign", 1),
            ("FrontAxis", 2),
            ("FrontAxisSign", 1),
            ("CoordAxis", 0),
            ("CoordAxisSign", 1),
            ("OriginalUpAxis", 1),
            ("OriginalUpAxisSign", 1),
        ] {
            self.integer(name, value)?;
        }
        for name in ["UnitScaleFactor", "OriginalUnitScaleFactor"] {
            self.property(name, ["double", "Number", ""], vec![Double(1.0)])?;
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
        let counts = [
            ("GlobalSettings", 1),
            ("Model", shapes + model.joints.len() + model.pieces.len()),
            ("Geometry", shapes),
            ("Material", 2),
            ("NodeAttribute", model.joints.len() + model.pieces.len()),
            ("Deformer", shapes + clusters),
            ("Pose", 1),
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
        let at = (at * SCALE).to_array().map(|v| Double(v.into())).into();
        self.property("Lcl Translation", ["Lcl Translation", "", "A"], at)?;
        let (z, y, x) = turn.to_euler(EulerRot::ZYX);
        let turns = [x, y, z].map(|v| Double(v.to_degrees().into())).into();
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
        for joint in &model.joints {
            let (mut at, mut turn, mut over) = (joint.position, joint.turn, 0);
            if let Some(i) = joint.parent {
                let parent = &model.joints[i];
                let back = parent.turn.inverse();
                (at, turn, over) = (back * (at - parent.position), back * turn, joints[i]);
            }
            let attribute =
                self.object("NodeAttribute", &joint.name, ["NodeAttribute", "LimbNode"])?;
            self.node("TypeFlags", &[Text("Skeleton")])?;
            self.close()?;
            let id = self.model(&joint.name, "LimbNode", at, turn, true)?;
            self.links.extend([(id, over), (attribute, id)]);
            joints.push(id);
        }
        Ok(joints)
    }

    /// Writes all versions of a piece and returns their models.
    fn piece(
        &mut self,
        model: &Model,
        piece: &Piece,
        joints: &[i64],
        material: i64,
    ) -> Result<Vec<i64>, Error> {
        let attribute = self.object("NodeAttribute", &piece.name, ["NodeAttribute", "LodGroup"])?;
        self.node("TypeFlags", &[Text("LodGroup")])?;
        self.close()?;
        let group = format!("{}_{}", model.name, piece.name);
        let id = self.model(&group, "LodGroup", Vec3::ZERO, Quat::IDENTITY, true)?;
        self.links.extend([(id, 0), (attribute, id)]);

        let mut meshes = Vec::new();
        for (i, shape) in piece.versions.iter().enumerate() {
            let name = format!("{group}_LOD{i}");
            // Tools that know nothing of versions would show all of them in one place.
            let mesh = self.model(&name, "Mesh", Vec3::ZERO, Quat::IDENTITY, i == 0)?;
            let geometry = self.geometry(&name, shape)?;
            let skin = self.object("Deformer", &name, ["Deformer", "Skin"])?;
            self.node("Version", &[Int(101)])?;
            self.node("Link_DeformAcuracy", &[Double(50.0)])?;
            self.close()?;
            self.links.extend([
                (mesh, id),
                (geometry, mesh),
                (material, mesh),
                (skin, geometry),
            ]);
            for (which, joint) in joints.iter().enumerate() {
                let cluster = self.cluster(model, which, shape)?;
                self.links.extend([(cluster, skin), (*joint, cluster)]);
            }
            meshes.push(mesh);
        }
        Ok(meshes)
    }

    fn geometry(&mut self, name: &str, shape: &Shape) -> Result<i64, Error> {
        let id = self.object("Geometry", name, ["Geometry", "Mesh"])?;
        self.node("GeometryVersion", &[Int(124)])?;
        self.node("Vertices", &[Doubles(numbers(&shape.mesh.points, SCALE))])?;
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
        let normals = shape
            .mesh
            .quads
            .iter()
            .flatten()
            .map(|i| shape.normals[*i as usize]);
        self.node(
            "Normals",
            &[Doubles(numbers(&normals.collect::<Vec<_>>(), 1.0))],
        )?;
        self.close()?;

        self.open("LayerElementMaterial", &[Int(0)])?;
        self.node("Version", &[Int(101)])?;
        self.node("Name", &[Text("")])?;
        self.node("MappingInformationType", &[Text("AllSame")])?;
        self.node("ReferenceInformationType", &[Text("IndexToDirect")])?;
        self.node("Materials", &[Ints(vec![0])])?;
        self.close()?;

        self.open("Layer", &[Int(0)])?;
        self.node("Version", &[Int(100)])?;
        for kind in ["LayerElementNormal", "LayerElementMaterial"] {
            self.open("LayerElement", &[])?;
            self.node("Type", &[Text(kind)])?;
            self.node("TypedIndex", &[Int(0)])?;
            self.close()?;
        }
        self.close()?;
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
        let bind = placed(model, joint);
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
        self.object("Pose", &model.name, ["Pose", "BindPose"])?;
        self.node("Type", &[Text("BindPose")])?;
        self.node("Version", &[Int(100)])?;
        self.node("NbPoseNodes", &[Int((joints.len() + meshes.len()) as i32)])?;
        let meshes = meshes.iter().map(|id| (*id, Mat4::IDENTITY));
        let joints = joints
            .iter()
            .enumerate()
            .map(|(i, id)| (*id, placed(model, i)));
        for (id, place) in meshes.chain(joints) {
            self.open("PoseNode", &[])?;
            self.node("Node", &[Long(id)])?;
            self.node("Matrix", &[matrix(place)])?;
            self.close()?;
        }
        self.close()
    }
}

/// Where a joint is, in centimeters.
fn placed(model: &Model, joint: usize) -> Mat4 {
    let joint = &model.joints[joint];
    Mat4::from_rotation_translation(joint.turn, joint.position * SCALE)
}

fn matrix(matrix: Mat4) -> Value<'static> {
    Doubles(matrix.to_cols_array().map(f64::from).into())
}

fn numbers(points: &[Vec3], scale: f32) -> Vec<f64> {
    points
        .iter()
        .flat_map(|p| (*p * scale).to_array().map(f64::from))
        .collect()
}
