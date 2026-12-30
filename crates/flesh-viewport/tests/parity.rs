//! Runs the shader's distance function next to the kernel's.

use std::{cell::RefCell, collections::HashMap, sync::Arc};

use flesh_kernel::{
    Armature, Bone, Brush, Clay, Contour, CrossSection, Detail, Expression, Eye, FatKind, Field,
    Floor, Form, Grain, Head, HeadMap, Hide, Joint, Mask, Miter, Mouth, Pad, Part, Pelt, Plate,
    Pose, Press, Quat, Root, Rooting, Scar, ScarRelief, Shaped, Skin, Smear, Stiff, Strap,
    TaperedCapsule, Tug, Turning, Vec2, Vec3, Web,
};
use flesh_viewport::{
    Change, ClayBuffer, FIELD_SHADER, Gpu, MovedSkin, PlateBuffers, ScarBuffers, Segment, SpaceMap,
    clawed_arm, head_buffer, hide_buffer, web_buffer,
};
use wgpu::util::DeviceExt;

/// The skin of the deer in `pieces`.
fn deer_map() -> Arc<HeadMap> {
    let file = include_str!("../../flesh-creature/pieces/deer.flesh");
    let list = |name: &str| {
        let from = file.find(&format!("{name} = [")).unwrap();
        file[from..].split_once('[').unwrap().1
    };
    let numbers = |text: &str| -> Vec<f32> {
        let numbers = text.split(|c: char| !(c.is_ascii_digit() || c == '.'));
        numbers.filter_map(|number| number.parse().ok()).collect()
    };
    let rows = list("skin").split("ends").next().unwrap();
    let spokes = numbers(rows.split(']').next().unwrap()).len();
    let ends = numbers(list("ends").split(']').next().unwrap());
    HeadMap::new(numbers(rows), spokes, [ends[0], ends[1]]).unwrap()
}

const PROBE_SHADER: &str = "
@group(1) @binding(0) var<storage, read> points: array<vec4f>;
@group(1) @binding(1) var<storage, read_write> distances: array<f32>;

@compute @workgroup_size(64)
fn probe(@builtin(global_invocation_id) id: vec3u) {
    count_all();
    if id.x < arrayLength(&points) {
        distances[id.x] = field_distance(points[id.x].xyz);
    }
}
";

/// The same for paint. The last number of a point is its plate, or below 0 for the skin.
const PAINT_SHADER: &str = "
@group(1) @binding(0) var<storage, read> points: array<vec4f>;
@group(1) @binding(1) var<storage, read_write> distances: array<f32>;

@compute @workgroup_size(64)
fn probe(@builtin(global_invocation_id) id: vec3u) {
    count_all();
    if id.x < arrayLength(&points) {
        let p = points[id.x];
        // So that the layout has all buffers.
        let distance = field_distance(p.xyz);
        let paint = painted(p.xyz, select(NO_PLATE, u32(max(p.w, 0.0)), p.w >= 0.0));
        distances[id.x] = select(paint, 9.0, distance > 1e9);
    }
}
";

/// The graphics card, with what takes long to get ready.
struct Card {
    gpu: Gpu,
    map: RefCell<SpaceMap>,
    pipelines: RefCell<HashMap<String, wgpu::ComputePipeline>>,
}

impl Card {
    fn open() -> Option<Self> {
        match Gpu::open(&wgpu::Instance::default(), None) {
            Ok(gpu) => Some(Self {
                map: SpaceMap::new(&gpu.device).into(),
                pipelines: RefCell::default(),
                gpu,
            }),
            Err(error) => {
                eprintln!("SKIPPED, no graphics device: {error}");
                None
            }
        }
    }

    fn pipeline(&self, probe: &str) -> wgpu::ComputePipeline {
        let mut pipelines = self.pipelines.borrow_mut();
        let new = || {
            let device = &self.gpu.device;
            let source = format!("{FIELD_SHADER}{probe}");
            let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: None,
                source: wgpu::ShaderSource::Wgsl(source.into()),
            });
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: None,
                layout: None,
                module: &shader,
                entry_point: Some("probe"),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        pipelines.entry(probe.into()).or_insert_with(new).clone()
    }
}

/// The distances without a map of the space around the creature. With one they have to be
/// the same.
fn shader_distances(
    card: &Card,
    field: &Field,
    scars: &ScarRelief,
    points: &[[f32; 4]],
) -> Vec<f32> {
    let [mapped, plain] =
        [true, false].map(|is_mapped| probe(card, field, scars, points, is_mapped));
    let has_clay = field.coat().is_some() || field.shells().iter().any(Option::is_some);
    for ((point, a), b) in points.iter().zip(&mapped).zip(&plain) {
        // Out where clay does not get to, the map leaves it out. Over a hollow the bare skin is
        // a little nearer, which makes a ray slower and nothing else.
        let is_near_enough = *a > 0.002 && b - a < 0.003;
        let is_clear = has_clay && *b > 0.002 && (a > b || is_near_enough);
        assert!(
            is_clear || (a - b).abs() < 1e-5,
            "at {point:?}: {a} with a map, {b} without"
        );
    }
    plain
}

fn probe(
    card: &Card,
    field: &Field,
    scars: &ScarRelief,
    points: &[[f32; 4]],
    is_mapped: bool,
) -> Vec<f32> {
    run(card, field, scars, None, points, is_mapped, PROBE_SHADER)
}

fn run(
    card: &Card,
    field: &Field,
    scars: &ScarRelief,
    mask: Option<&Mask>,
    points: &[[f32; 4]],
    is_mapped: bool,
    probe: &str,
) -> Vec<f32> {
    let gpu = &card.gpu;
    let device = &gpu.device;
    let pipeline = card.pipeline(probe);
    let segments = Segment::all(field);
    let input = |contents: &[u8]| {
        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents,
            usage: wgpu::BufferUsages::STORAGE,
        })
    };
    let output = |usage| {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: size_of_val(points) as u64 / 4,
            usage,
            mapped_at_creation: false,
        })
    };
    let result = output(wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC);
    let readback = output(wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST);
    let scar_height = scars.max_relief();
    let scars = ScarBuffers::new(device, scars);
    let plates = PlateBuffers::new(device, field);
    let webs = web_buffer(device, field);
    let heads = head_buffer(device, field);
    let hide = hide_buffer(device, field);
    let mut clay = ClayBuffer::new(device);
    let mask = mask.map(|mask| (mask, Vec3::X));
    clay.update(device, &gpu.queue, field, mask, None);
    let segments = input(bytemuck::cast_slice(&segments));
    let points_in = input(bytemuck::cast_slice(points));
    let moved = MovedSkin::new(device, &gpu.queue, field);
    let group = |index, buffers: &[(u32, &wgpu::Buffer)]| {
        let mut entries: Vec<_> = buffers
            .iter()
            .map(|(binding, buffer)| wgpu::BindGroupEntry {
                binding: *binding,
                resource: buffer.as_entire_binding(),
            })
            .collect();
        if index == 0 {
            let views = moved.views();
            entries.extend(views.map(|(binding, view)| wgpu::BindGroupEntry {
                binding,
                resource: wgpu::BindingResource::TextureView(view),
            }));
        }
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(index),
            entries: &entries,
        })
    };
    let mut shape = vec![
        (0, &segments),
        (2, &scars.chunks),
        (3, &scars.points),
        (5, &plates.plates),
        (6, &plates.corners),
        (7, &webs),
        (8, clay.buffer()),
        (9, &heads),
        (16, &hide),
    ];
    let mut map = card.map.borrow_mut();
    let no_map = input(&[0; 64]);
    if is_mapped {
        map.update(gpu, field, scar_height, (&shape, &moved), &Change::all());
        shape.push((10, map.buffer()));
    } else {
        shape.push((10, &no_map));
    }
    let shape = group(0, &shape);
    let probe = group(1, &[(0, &points_in), (1, &result)]);
    let mut encoder = device.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &shape, &[]);
        pass.set_bind_group(1, &probe, &[]);
        pass.dispatch_workgroups(points.len().div_ceil(64) as u32, 1, 1);
    }
    encoder.copy_buffer_to_buffer(&result, 0, &readback, 0, result.size());
    gpu.queue.submit([encoder.finish()]);
    readback.map_async(wgpu::MapMode::Read, .., |_| {});
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let mapped = readback.get_mapped_range(..).unwrap();
    bytemuck::cast_slice(&mapped).to_vec()
}

/// A bent limb of two bones that share one lumpy contour.
fn contoured(wring: [f32; 2]) -> Field {
    let spokes = 9;
    let numbers = (0..7 * spokes).map(|i| 1.0 + 0.4 * (i as f32 * 1.7).sin());
    let contour = Contour::new(numbers.collect(), spokes).unwrap();
    let knee = Vec3::new(0.1, 0.0, 0.0);
    let ends = [Vec3::new(-0.5, 0.1, 0.0), Vec3::new(0.3, -0.5, 0.2)];
    let bone = |a, b, radii, span| {
        let sections = [CrossSection::new(1.3, 0.2, 0.1), CrossSection::ROUND];
        let contour = contour.clone();
        let axis = |a: Vec3, b: Vec3| (b - a).normalize();
        let way = (axis(ends[0], knee) + axis(knee, ends[1])).normalize();
        let own = axis(a, b);
        let ways = if a == knee { [way, own] } else { [own, way] };
        let miter = Miter::new(own, ways, Vec3::Z);
        TaperedCapsule::curved(a, b, radii, [0.02, -0.02], Vec3::Z, sections)
            .mitred(miter)
            .shaped(Some(Shaped { contour, span }))
            .wrung(wring)
    };
    let part = |name: &str, capsule: TaperedCapsule, continues| Part {
        name: name.into(),
        rest: capsule.clone(),
        posed: capsule,
        softness: 0.06,
        detail: None,
        is_muscle: false,
        continues,
        is_secondary: false,
        rooting: Rooting::GoesOn,
    };
    Field::new(vec![
        part("upper", bone(ends[0], knee, [0.2, 0.15], [0.0, 0.5]), false),
        part("lower", bone(knee, ends[1], [0.15, 0.1], [0.5, 1.0]), true),
    ])
}

/// Two crossing bones with every section control turned up, plus a lone sphere.
fn tortured() -> Field {
    let part = |name: &str, capsule: TaperedCapsule, softness| Part {
        name: name.into(),
        rest: capsule.clone(),
        posed: capsule,
        softness,
        detail: None,
        is_muscle: false,
        continues: false,
        is_secondary: false,
        rooting: Rooting::GoesOn,
    };
    let bone =
        |along: Vec3, sections| TaperedCapsule::new(-along, along, 0.2, 0.08, Vec3::Z, sections);
    let shaped = CrossSection::new;
    let across = [shaped(2.0, 1.0, 0.0), shaped(0.5, 0.2, 1.0)];
    let upright = [CrossSection::ROUND, shaped(1.5, 0.6, 0.5)];
    let ends = [Vec3::new(-0.5, -0.4, 0.1), Vec3::new(-0.3, -0.7, -0.1)];
    let level = [shaped(2.2, 0.0, 0.0), shaped(0.6, 0.0, 0.0)];
    let level = TaperedCapsule::curved(ends[0], ends[1], [0.16, 0.08], [0.0; 2], Vec3::Z, level)
        .swollen(0.03);
    let ball = TaperedCapsule::sphere(Vec3::splat(0.4), 0.2);
    Field::new(vec![
        part("across", bone(Vec3::X, across), 0.0),
        part("upright", bone(Vec3::Y, upright), 0.25),
        part("ball", ball, 0.0),
        part("level", level, 0.1),
    ])
}

/// The arm with plates and a rod at every depth, and a scar across them.
fn plated_arm() -> Armature {
    let mut armature = clawed_arm();
    let bare = armature.compile().unwrap();
    let hit = |x: f32, y: f32| bare.raycast(Vec3::new(x, y, 1.0), -Vec3::Z);
    for (i, depth) in [1.5, 0.8, 0.3, -0.7].into_iter().enumerate() {
        let (x, y) = (-0.41 + 0.09 * i as f32, 0.18 - 0.075 * i as f32);
        let around = (0..60).filter_map(|i| {
            let (sin, cos) = (i as f32 * 0.105).sin_cos();
            // A notch in the side, so that not all of the outline bulges.
            let r = 0.034 - 0.016 * (-8.0 * (1.0 - cos)).exp();
            hit(x + r * cos, y + r * sin)
        });
        let mut plate = Plate::drawn(format!("plate{i}"), &bare, &around.collect::<Vec<_>>());
        plate.as_mut().unwrap().depth = depth;
        plate.as_mut().unwrap().swell = i as f32;
        let mut plate = plate.unwrap();
        if i == 0 {
            // A hole of the same shape, but smaller.
            let count = plate.outline.len();
            let middle = plate.outline.iter().sum::<Vec3>() / count as f32;
            let hole: Vec<_> = plate.outline.iter().map(|p| p.lerp(middle, 0.6)).collect();
            plate.outline.extend(hole);
            plate.holes = vec![count];
        }
        armature.add_plate(plate);
    }
    let line = (0..40).filter_map(|i| hit(0.05 + 0.003 * i as f32, 0.03 + 0.0028 * i as f32));
    let rod = Plate::drawn("rod", &bare, &line.collect::<Vec<_>>()).unwrap();
    armature.add_plate(rod);
    armature
}

/// It again, with scars across the plates.
fn plated() -> (Field, ScarRelief) {
    let flesh = plated_arm().compile().unwrap();
    let mut scars = vec![Scar::new(0.01)];
    for i in 0..150 {
        let (x, y) = (-0.44 + 0.0025 * i as f32, 0.2 - 0.0021 * i as f32);
        let Some(p) = flesh.raycast(Vec3::new(x, y, 1.0), -Vec3::Z) else {
            continue;
        };
        if !scars.last_mut().unwrap().push(&flesh, p) {
            scars.push(Scar::new(0.01));
        }
    }
    let strands: Vec<_> = scars.iter().map(|scar| scar.strand(&flesh)).collect();
    let relief = ScarRelief::new(&strands);
    assert!(relief.chunks().iter().any(|chunk| chunk.on_plate));
    (flesh, relief)
}

/// A finger with a claw that bends a little, and one with skin over its solid end.
fn solid() -> Field {
    let mut armature = Armature::new("palm", Joint::new(Vec3::ZERO, 0.08, 0.05));
    let mut pose = Pose::default();
    for (i, x) in [-0.05, 0.05].into_iter().enumerate() {
        let form = Form {
            sharp: 0.9,
            width: [0.6, 1.4][i],
            hollow: 0.6,
            hook: Vec3::new(0.1, -0.5, 0.0),
            cover: [0.2, 0.9][i],
            bulge: [0.8, 0.0][i],
            ridges: [0.7, 0.0][i],
            rings: 7.0,
            ..Form::default()
        };
        let mut last = Armature::ROOT;
        for bone in 0..4 {
            let at = Vec3::new(x, 0.0, 0.1 + 0.08 * bone as f32);
            let solid = Bone {
                solid: if bone > 1 { 0.7 } else { 0.0 },
                form,
                ..Bone::default()
            };
            let joint = Joint::new(at, 0.025, 0.02);
            last = armature.grow(last, format!("bone{i}.{bone}"), joint, solid);
            pose.bend(last, Quat::from_rotation_x(0.3));
        }
    }
    let field = armature.compile_posed(&pose).unwrap();
    assert_eq!(field.plates().iter().filter(|p| p.is_limb).count(), 2);
    field
}

/// Two fingers with skin between them, apart and half shut.
fn webbed() -> [Field; 2] {
    let palm = Joint::new(Vec3::ZERO, 0.08, 0.05);
    let mut armature = Armature::new("palm", palm);
    let fingers = [-1.0, 1.0].map(|side| {
        let joint = |x: f32, y: f32| Joint::new(Vec3::new(side * x, y, 0.0), 0.02, 0.01);
        let name = |i: u32| format!("finger{side}.{i}");
        let base = armature.sprout(Armature::ROOT, None, name(0), joint(0.04, 0.03));
        let knuckle = armature.grow(base, name(1), joint(0.1, 0.18), Bone::default());
        armature.grow(knuckle, name(2), joint(0.15, 0.3), Bone::default());
        base
    });
    armature.add_web(Web {
        name: "skin".into(),
        sides: [-1.0, 1.0].map(|side| {
            [(1, 0.0), (2, 0.9)]
                .map(|(i, along)| Root::on(format!("finger{side}.{i}"), along))
                .into()
        }),
        thickness: 0.004,
        hollow: 0.6,
    });
    let mut shut = Pose::default();
    shut.bend(fingers[0], Quat::from_rotation_z(-0.3));
    [Pose::default(), shut].map(|pose| armature.compile_posed(&pose).unwrap())
}

/// A body with a wing and a fin that were drawn onto it, on places beside the bone, as it stands
/// and with the arm down.
fn drawn() -> [Field; 2] {
    let joint = |x: f32, y: f32, radius| Joint::new(Vec3::new(x, y, 0.0), radius, 0.04);
    let mut body = Armature::new("hip", joint(0.0, 0.0, 0.1));
    let neck = body.grow(
        Armature::ROOT,
        "neck",
        joint(0.0, 0.5, 0.08),
        Bone::default(),
    );
    let shoulder = body.sprout(
        Armature::ROOT,
        Some((neck, 0.8)),
        "arm.0",
        joint(0.06, 0.4, 0.04),
    );
    body.grow(shoulder, "arm.1", joint(0.4, 0.45, 0.03), Bone::default());
    let on = |home: &str, along, offset| Root {
        offset,
        ..Root::on(home, along)
    };
    let side = |y: f32| Vec3::new(0.08, 0.0, y);
    body.add_web(Web {
        name: "wing".into(),
        sides: [
            [0.2, 0.5, 0.8].map(|t| on("neck", t, side(0.01))).into(),
            [0.7, 0.3]
                .map(|t| on("arm.1", t, Vec3::new(0.0, -0.01, 0.02)))
                .into(),
        ],
        thickness: 0.02,
        hollow: 0.4,
    });
    let fin = |far: f32| {
        [0.1, 0.4, 0.8]
            .map(|t| on("neck", t, Vec3::new(-far, 0.0, 0.02)))
            .into()
    };
    body.add_web(Web {
        name: "fin".into(),
        sides: [fin(0.07), fin(0.25)],
        thickness: 0.006,
        hollow: 0.3,
    });
    let mut down = Pose::default();
    down.bend(shoulder, Quat::from_rotation_z(-0.7));
    [Pose::default(), down].map(|pose| body.compile_posed(&pose).unwrap())
}

/// A deer's head on a bent neck, and a small one on the side of that.
/// Two heads and an odd eye or two, which `snarl` this much.
fn headed(snarl: f32) -> Field {
    let joint = |x: f32, y: f32, z: f32, radius| Joint::new(Vec3::new(x, y, z), radius, 0.03);
    let mut armature = Armature::new("chest", joint(0.0, 0.0, 0.0, 0.07));
    let neck = joint(0.0, 0.3, 0.1, 0.045);
    let neck = armature.grow(Armature::ROOT, "neck", neck, Bone::default());
    let ends = [
        ("nose", joint(0.0, 0.28, 0.35, 0.02)),
        ("other", joint(0.2, 0.4, 0.1, 0.02)),
    ];
    // One roars, and the other shows its fangs and has cheeks.
    let grin = Mouth {
        smile: 0.7,
        teeth: 6,
        blunt: 0.6,
        flat: 0.8,
        fangs: 1.0,
        gums: 0.05,
        ridges: 1.0,
        gullet: 0.8,
        folds: 1.0,
        sockets: 0.6,
        cheeks: 0.2,
        throat: 1.1,
        round_corners: 0.04,
        open: 0.3,
        ..Mouth::default()
    };
    let roar = Mouth {
        open: 0.8,
        teeth: 11,
        overbite: 1.0,
        sockets: 1.0,
        lean: 0.3,
        uneven: 0.6,
        tongue: 0.8,
        full: 0.0,
        thick: 0.7,
        ..Mouth::default()
    };
    let mut roar = roar.bent(0.3, 0.03, 0.06).bent(0.7, -0.02, 0.04);
    roar.hinge = Vec2::new(0.05, 0.02);
    roar.longer[0][4] = 2.5;
    for ((name, end), mouth) in ends.into_iter().zip([roar, grin]) {
        armature.grow(neck, name, end, Bone::default());
        armature.add_head(Head {
            name: format!("head on {name}").into(),
            home: name.into(),
            map: deer_map(),
            overhang: Head::OVERHANG,
            up: Vec3::Y,
            softness: 0.12,
            mouth: Some(mouth),
        });
    }
    let rest = armature.compile().unwrap();
    // On the cheek, on top of the snout, and wide awake on the chest.
    for (i, from) in [[1.0, 0.33, 0.2], [0.0, 1.0, 0.28], [0.3, 0.0, 1.0]]
        .map(Vec3::from_array)
        .into_iter()
        .enumerate()
    {
        let to = [
            Vec3::new(0.0, 0.29, 0.2),
            Vec3::new(0.0, 0.29, 0.28),
            Vec3::ZERO,
        ][i];
        let hit = rest.raycast(from, (to - from).normalize()).unwrap();
        let mut eye = Eye::on(format!("eye{i}"), &rest, hit, 0.012 + 0.008 * i as f32).unwrap();
        eye.open = 0.5 * i as f32;
        if i == 0 {
            // Looks aside from behind a heavy lid.
            (eye.bulge, eye.look) = (1.0, Vec2::new(0.4, -0.3));
            eye.lift = [0.0, 0.1, 0.4, 0.2, 0.0, 0.0, 0.0, 0.0].into();
        } else if i == 1 {
            // A socket that shuts like a purse.
            (eye.lids, eye.rim) = (5, Eye::ring());
            (eye.has_ball, eye.is_socket, eye.depth) = (false, true, 1.6);
            eye.lift = [0.2; 8].into();
        } else if i == 2 {
            // A gill.
            (eye.lids, eye.has_ball, eye.open, eye.depth) = (1, false, 0.4, 1.5);
        }
        armature.add_eye(eye);
    }
    // It snarls with one lip each and wrinkles its nose.
    armature.set_expression(Expression {
        name: "snarl".into(),
        openings: vec![("eye0".into(), 0.2)],
        ..Expression::default()
    });
    let tugs = [
        ("nose", [0.06, 0.02, 0.8], 0.25, [0.02, 0.09, -0.02]),
        ("nose", [0.05, -0.12, 0.72], 0.2, [0.0, -0.07, 0.0]),
        ("other", [0.0, 0.12, 0.6], 0.3, [0.0, 0.05, -0.09]),
        ("neck", [0.0, 0.0, 1.0], 1.5, [0.3, 0.1, 0.4]),
    ];
    for (i, (home, at, reach, pull)) in tugs.into_iter().enumerate() {
        armature.add_tug(Tug {
            name: format!("tug{i}").into(),
            of: "snarl".into(),
            home: home.into(),
            along: 0.5,
            at: at.into(),
            reach,
            pull: pull.into(),
        });
    }
    let mut pose = Pose::default();
    pose.bend(neck, Quat::from_rotation_x(0.5));
    pose.express("snarl", snarl);
    let field = armature.compile_posed(&pose).unwrap();
    assert_eq!(field.tugs().len(), if snarl > 0.0 { 4 } else { 0 });
    field
}

/// A jaw that is posed open, with clay on it.
fn chewing() -> [Field; 2] {
    let joint = |y: f32, z: f32, radius| Joint::new(Vec3::new(0.0, y, z), radius, 0.03);
    let mut armature = Armature::new("chest", joint(0.0, 0.0, 0.07));
    let neck = armature.grow(
        Armature::ROOT,
        "neck",
        joint(0.3, 0.1, 0.045),
        Bone::default(),
    );
    armature.grow(neck, "nose", joint(0.28, 0.35, 0.02), Bone::default());
    armature.add_head(Head {
        name: "head".into(),
        home: "nose".into(),
        map: deer_map(),
        overhang: Head::OVERHANG,
        up: Vec3::Y,
        softness: 0.12,
        mouth: Some(Mouth {
            open: 0.2,
            teeth: 0,
            lips: std::array::from_fn(|i| [0.0, -0.02, -0.035, -0.02][i % 4]),
            bends: 9,
            ..Mouth::default()
        }),
    });
    // A nostril under the clay.
    let bare = armature.compile().unwrap();
    let hit = bare.raycast(Vec3::new(1.0, 0.22, 0.22), -Vec3::X).unwrap();
    let mut hole = Eye::on("nostril", &bare, hit, 0.012).unwrap();
    (hole.has_ball, hole.open, hole.depth) = (false, 1.0, 1.5);
    armature.add_eye(hole);
    let mold = armature.compile().unwrap();
    let mut clay = Clay::new(mold.clone());
    let mut lump = Scar::sculpting(Brush::Clay, 0.03, 1.0);
    for i in 0..20 {
        let from = Vec3::new(1.0, 0.24 - 0.002 * i as f32, 0.12 + 0.01 * i as f32);
        if let Some(p) = mold.raycast(from, -Vec3::X) {
            lump.extend(clay.bind(p));
        }
    }
    clay.add(&[lump]);
    assert!(clay.high() > 0.002);
    let mut pose = Pose::default();
    pose.bend(neck, Quat::from_rotation_x(0.3));
    pose.open("head", Some(0.8));
    let mut field = armature.compile_posed(&pose).unwrap();
    field.set_clay(Some(Arc::new(clay)));
    [mold, field]
}

/// The field with ridged and cracked scales all over it.
fn dressed(rest: &Field, field: &Field) -> Field {
    let grain = |size: f32| Grain {
        size,
        ridge: 1.0,
        keel: 0.6,
        lean: 0.4,
        rough: 0.8,
        marks: 0.6,
        speckle: 0.7,
        ..Grain::default()
    };
    let hide = Hide {
        zones: [0.05, 0.03, 0.04].map(grain),
        ..Hide::default()
    };
    let mut field = field.clone();
    field.set_hide(Some(&Pelt::lay(rest, &[hide]).unwrap()));
    field
}

/// Every brush, on the upper arm and over the elbow.
fn sculpted(arm: &Field) -> Arc<Clay> {
    let hit = |x: f32, y: f32| arm.raycast(Vec3::new(x, y, 1.0), -Vec3::Z);
    let strokes = [
        (Brush::Clay, 0.03, 0.8),
        (Brush::Clay, 0.06, -0.5),
        (Brush::Crease, 0.03, 0.8),
        (Brush::Smooth, 0.04, 0.5),
        (Brush::Move, 0.06, 1.0),
        (Brush::Folds, 0.06, 1.0),
        (Brush::Scar, 0.03, -1.0),
        (Brush::Edge, 0.04, 0.8),
        (Brush::Inflate, 0.05, 0.6),
        (Brush::Bone, 0.06, 1.0),
        // These are for the finest grid.
        (Brush::Crease, 0.0025, 1.0),
        (Brush::Inflate, 0.003, 1.0),
        (Brush::Vein, 0.004, 0.8),
        (Brush::Vein, 0.02, -0.6),
    ];
    let mut clay = Clay::new(arm.clone());
    for (i, (brush, width, strength)) in (0..).zip(strokes) {
        let mut sculpt = Scar::sculpting(brush, width, strength);
        for k in 0..if brush == Brush::Move { 1 } else { 30 } {
            let x = -0.3 + 0.01 * k as f32;
            if let Some(p) = hit(x, 0.1 - 0.02 * (i % 6) as f32 - 0.7 * (x + 0.3)) {
                sculpt.extend(clay.bind(p));
                if brush == Brush::Move {
                    sculpt.extend(clay.bind(p + Vec3::new(0.0, 0.01, 0.05)));
                }
            }
        }
        assert!(sculpt.is_visible());
        clay.add(&[sculpt]);
    }
    assert!(clay.high() > 0.01 && clay.depth() > 0.005);
    assert!(!clay.tables().is_empty());
    Arc::new(clay)
}

/// A leg that lay on a flank and swung off it, with clay over both.
fn uncovered() -> Field {
    let joint = |at: [f32; 3], radius: f32| Joint::new(Vec3::from(at), radius, 0.03);
    let mut body = Armature::new("rump", joint([-0.3, 0.0, 0.0], 0.1));
    let chest = joint([0.3, 0.0, 0.0], 0.1);
    let chest = body.grow(Armature::ROOT, "chest", chest, Bone::default());
    let hip = joint([0.0, 0.0, 0.07], 0.05);
    let hip = body.sprout(Armature::ROOT, Some((chest, 0.5)), "hip", hip);
    let foot = joint([0.2, 0.0, 0.1], 0.04);
    body.grow(hip, "foot", foot, Bone::default());
    let mold = body.compile().unwrap();
    let mut clay = Clay::new(mold.clone());
    for x in [0.08, 0.16] {
        let mut stroke = Scar::sculpting(Brush::Clay, 0.03, 1.0);
        for i in -20..=20 {
            let from = Vec3::new(x, 0.005 * i as f32, 1.0);
            stroke.extend(clay.bind(mold.raycast(from, -Vec3::Z).unwrap()));
        }
        clay.add(&[stroke]);
    }
    let mut pose = Pose::default();
    pose.bend(hip, Quat::from_rotation_z(1.7));
    let mut posed = body.compile_posed(&pose).unwrap();
    posed.set_clay(Some(Arc::new(clay)));
    posed
}

/// The same body in another pose with clay, some patches of which keep their shape.
fn solid_clay(rest: &Field, posed: &Field) -> Field {
    let clay = sculpted(rest);
    let mut dabs = Vec::new();
    for i in 0..60 {
        let from = Vec3::new(
            -0.3 + 0.06 * (i % 10) as f32,
            0.25 - 0.06 * (i / 10) as f32,
            1.0,
        );
        if let Some(p) = rest.raycast(from, -Vec3::Z) {
            let mut dab = Scar::painting("solid".into(), 0.028, 1.0);
            dab.extend(clay.bind(p));
            dab.extend(clay.bind(p + Vec3::X * 0.004));
            dabs.push(vec![dab]);
        }
    }
    let mask = Mask::over(&clay, None, &"solid".into(), &dabs).unwrap();
    let stiff = Stiff::new(&mask, clay.high()).unwrap();
    assert!(stiff.patches().len() > 5, "{}", stiff.patches().len());
    let mut field = posed.clone();
    field.set_stiff(Some(Arc::new(stiff)));
    field.set_clay(Some(clay));
    let coat = field.coat().unwrap();
    assert!(coat.stiff().is_some() && coat.stiff_near().iter().any(|near| near.len() > 1));
    field
}

/// Paint is looked up in the same place on both sides: on the skin and on plates, next to
/// clay, at rest and bent.
#[test]
fn the_shader_finds_the_same_paint() {
    let Some(card) = Card::open() else {
        return;
    };
    let armature = plated_arm();
    let mut flesh = armature.compile().unwrap();
    let rest = flesh.clone();
    let mut strokes = Vec::new();
    let body = Clay::new(rest.clone());
    for (width, strength) in [(0.08, 0.9), (0.015, 1.0), (0.03, -0.6)] {
        let mut stroke = Scar::painting("mist".into(), width, strength);
        for k in 0..40 {
            let from = Vec3::new(-0.3 + 0.01 * k as f32, 0.12 - 0.006 * k as f32, 1.0);
            if let Some(p) = rest.raycast(from, -Vec3::Z) {
                stroke.extend(body.bind(p));
            }
        }
        strokes.push(vec![stroke]);
    }
    let bare = rest.plates().iter().filter(|plate| plate.peel > 0.0);
    for plate in bare {
        let mut stroke = Scar::painting("mist".into(), 1.5 * plate.radius, 1.0);
        stroke.extend(Clay::on_plate(plate).bind(plate.on_sheet(Vec3::ZERO)));
        strokes.push(vec![stroke]);
    }
    let mut mask = Mask::new("mist".into(), &rest);
    mask.follow(&rest, &strokes);
    flesh.set_clay(Some(sculpted(&rest)));

    let mut pose = Pose::default();
    pose.bend(armature.find("elbow").unwrap(), Quat::from_rotation_z(0.7));
    let bent = armature.compile_posed(&pose).unwrap();
    let stiff = solid_clay(&rest, &bent);
    for field in [&flesh, &bent, &stiff] {
        let posed = mask.on(field);
        let mut points = Vec::new();
        for i in 0..160 * 160 {
            let at = Vec3::new((i % 160) as f32, (i / 160) as f32, 0.0) / 160.0 - 0.5;
            let hit = field.raycast(Vec3::new(1.2 * at.x, 1.2 * at.y, 1.0), -Vec3::Z);
            let Some(p) = hit else {
                continue;
            };
            let near = field.plate_at(p);
            let mut plates = field.plates().iter();
            let plate = near.and_then(|near| plates.position(|plate| plate.name == near.name));
            points.push(p.extend(plate.map_or(-1.0, |i| i as f32)).into());
        }
        let scars = ScarRelief::default();
        let shown = run(
            &card,
            field,
            &scars,
            Some(&mask),
            &points,
            true,
            PAINT_SHADER,
        );
        let mut painted = [0; 2];
        for ([x, y, z, plate], shown) in points.iter().zip(&shown) {
            let p = Vec3::new(*x, *y, *z);
            let paint = posed.at(p, (*plate >= 0.0).then_some(*plate as usize));
            painted[usize::from(*plate >= 0.0)] += usize::from(paint > 0.5);
            assert!((paint - shown).abs() < 0.02, "{p} {plate}: {paint} {shown}");
        }
        assert!(painted.iter().all(|n| *n > 10), "{painted:?}");
    }
}

/// The skin is then so far out that the mask knows nothing about that place itself.
#[test]
fn paint_has_no_holes_over_thick_fat() {
    let Some(card) = Card::open() else {
        return;
    };
    let joint = |y: f32| Joint::new(Vec3::Y * y, 0.12, 0.02);
    let mut body = Armature::new("pelvis", joint(0.0));
    body.grow(Armature::ROOT, "chest", joint(0.5), Bone::default());
    let rest = body.compile().unwrap();
    let mut dabs = Scar::painting("fat".into(), 0.1, 1.0);
    let bare = Clay::new(rest.clone());
    for i in 0..=10 {
        let from = Vec3::new(0.0, 0.17 + 0.016 * i as f32, 1.0);
        dabs.extend(bare.bind(rest.raycast(from, -Vec3::Z).unwrap()));
    }
    let mut mask = Mask::new("fat".into(), &rest);
    mask.follow(&rest, &[vec![dabs]]);
    let smear = Arc::new(Smear::new(&mask, &rest).expect("there is paint"));
    let kind = FatKind {
        thick: 1.0,
        loose: 0.0,
        hang: 0.0,
        lumps: 0.0,
    };
    body.set_pads(vec![Pad { smear, kind }]);
    let mut fat = body.compile().unwrap();
    let mut clay = Clay::new(fat.clone());
    clay.follow(&fat, &[]);
    fat.set_clay(Some(Arc::new(clay)));

    let posed = mask.on(&fat);
    let mut points = Vec::new();
    for i in 0..100 * 100 {
        let at = Vec3::new((i % 100) as f32, (i / 100) as f32, 0.0) / 100.0;
        let from = Vec3::new(0.4 * (at.x - 0.5), 0.6 * at.y - 0.05, 1.0);
        points.extend(
            fat.raycast(from, -Vec3::Z)
                .map(|p| p.extend(-1.0).to_array()),
        );
    }
    let scars = ScarRelief::default();
    let shown = run(
        &card,
        &fat,
        &scars,
        Some(&mask),
        &points,
        true,
        PAINT_SHADER,
    );
    let mut painted = 0;
    let mut off: Vec<(f32, Vec3)> = Vec::new();
    for ([x, y, z, _], shown) in points.iter().zip(&shown) {
        let p = Vec3::new(*x, *y, *z);
        let paint = posed.at(p, None);
        painted += usize::from(paint > 0.5);
        if (paint - shown).abs() >= 0.05 {
            off.push((paint - shown, p));
        }
    }
    assert!(painted > 1000, "{painted}");
    let worst = off.iter().max_by(|a, b| a.0.abs().total_cmp(&b.0.abs()));
    assert!(off.is_empty(), "{} of {painted}, {worst:?}", off.len());
}

/// Strokes over the bare plates, each of which has clay of its own.
fn sculpted_plates(plated: &Field) -> Field {
    let brushes = [Brush::Clay, Brush::Edge, Brush::Crease, Brush::Clay];
    let mut shells = Vec::new();
    for (plate, brush) in plated.plates().iter().zip(brushes) {
        let mut clay = Clay::on_plate(plate);
        let mut sculpt = Scar::sculpting(brush, 0.4 * plate.radius, 0.9);
        for k in 0..20 {
            let at = Vec3::new((k as f32 - 10.0) * 0.06 * plate.radius, 0.0, 0.0);
            sculpt.extend(clay.bind(plate.on_sheet(at)));
        }
        clay.add(&[sculpt]);
        assert!(!clay.is_bare());
        shells.push(Arc::new(clay));
    }
    let mut flesh = plated.clone();
    flesh.set_shells(&shells);
    flesh
}

/// A bent limb with bands of muscle that go around it, whole and cut into blocks.
fn strapped() -> Field {
    let mut arm = Armature::new("shoulder", Joint::new(Vec3::NEG_X * 0.4, 0.09, 0.03));
    let elbow = arm.grow(
        Armature::ROOT,
        "elbow",
        Joint::new(Vec3::ZERO, 0.08, 0.03),
        Bone::default(),
    );
    let hand = Joint::new(Vec3::X * 0.4, 0.06, 0.03);
    arm.grow(elbow, "hand", hand, Bone::default());
    let flesh = arm.compile().unwrap();
    let on = |x: f32, turn: f32| {
        let out = Vec3::new(0.0, turn.sin(), turn.cos());
        flesh.settle_at_rest(Vec3::X * x + out * 0.07)
    };
    for (i, (blocks, layer, ends)) in [
        (1, 1, [on(-0.3, 0.0), on(0.2, 0.5)]),
        (4, 1, [on(-0.35, 1.5), on(0.25, 1.4)]),
        (1, 2, [on(-0.25, 2.5), on(-0.05, 0.3)]),
    ]
    .into_iter()
    .enumerate()
    {
        let mut strap = Strap::between(format!("m{i}"), &flesh, ends).unwrap();
        strap.bulges[0].radius = 0.035;
        (strap.flat, strap.blocks, strap.layer) = (0.8, blocks, layer);
        strap.soft = 0.4 * i as f32;
        strap.wide = [1.0 + i as f32, 1.0];
        arm.add_strap(strap);
    }
    let mut pose = Pose::default();
    pose.bend(elbow, Quat::from_rotation_z(0.9));
    let field = arm.compile_posed(&pose).unwrap();
    assert_eq!(field.strap("m1").count(), 4);
    field
}

#[test]
fn shader_and_kernel_agree() {
    let Some(card) = Card::open() else {
        return;
    };
    let armature = clawed_arm();
    let arm = armature.compile().unwrap();
    let elbow = armature.find("elbow").unwrap();
    let elbow = armature.hinge(elbow).unwrap();
    let mut shut = Pose::default();
    shut.bend(
        elbow.joint,
        Quat::from_axis_angle(elbow.axis, elbow.range[1]),
    );
    let folded = armature.compile_posed(&shut).unwrap();
    assert!(folded.folds().iter().any(Option::is_some));
    let [bony, plump] = [-1.0, 1.0].map(|fat| {
        let mut armature = armature.clone();
        armature.set_fat(fat);
        armature.compile_posed(&shut).unwrap()
    });
    // Fingers that curl into each other and against the arm.
    let mut fist = Pose::default();
    for (i, joint) in armature.joints(&Pose::default()).iter().enumerate() {
        let turn = Quat::from_rotation_z(0.4 * (i as f32).sin());
        if armature.name(joint.0).ends_with("knuckle") {
            fist.bend(joint.0, turn);
        }
    }
    let mut thick = armature.clone();
    thick.set_fat(0.8);
    let touching = thick.compile_posed(&fist).unwrap();
    assert!(touching.groups().len() > 1 && !touching.contacts().is_empty());
    let mut scars = [Scar::new(0.02), Scar::new(0.012)];
    for i in 0..40 {
        let t = i as f32 / 40.0;
        scars[0].push(
            &arm,
            Vec3::new(-0.2, 0.0, 0.05).lerp(Vec3::new(0.2, 0.2, 0.12), t),
        );
        scars[1].push(
            &arm,
            Vec3::new(-0.06, -0.2, 0.05).lerp(Vec3::new(-0.02, 0.0, 0.08), t),
        );
    }
    let strands = scars.each_ref().map(|scar| scar.strand(&arm));
    let scarred = ScarRelief::new(&strands);
    let smooth = ScarRelief::default;
    let (plated, gouged) = plated();
    let clay = sculpted(&arm);
    let [mut carved, mut carved_shut] = [arm.clone(), folded.clone()];
    // A hand that is turned over wrings the forearm.
    let wrist = armature.find("wrist").unwrap();
    let [along, _] = armature.limb_beyond(wrist);
    let turn = Quat::from_axis_angle(along, 1.2);
    let mut armature = armature.clone();
    armature.set_turning(wrist, Turning::Free);
    let mut wrung = armature
        .compile_posed(Pose::default().bend(wrist, turn))
        .unwrap();
    assert!(
        wrung
            .parts()
            .iter()
            .any(|part| part.posed.wring() != [0.0; 2])
    );
    wrung.set_clay(Some(clay.clone()));
    carved.set_clay(Some(clay.clone()));
    carved_shut.set_clay(Some(clay));
    // With and without clay on the skin next to them.
    let hard = sculpted_plates(&plated);
    let mut both = hard.clone();
    both.set_clay(Some(sculpted(&arm)));
    assert!(both.coat().is_some() && both.shells().iter().flatten().count() == 4);
    assert!(carved.coat().unwrap().is_still());
    assert!(!carved_shut.coat().unwrap().is_still());
    let [open, closing] = webbed();
    assert_eq!(open.webs().len(), 2);
    let [spread, down] = drawn();
    assert!(spread.webs().iter().any(|web| web.is_frill));
    let [headed, snarling] = [0.0, 1.0].map(headed);
    assert_eq!(headed.heads().len(), 2);
    let [scaly, scaly_shut] = [&arm, &folded].map(|field| dressed(&arm, field));
    let [shut_head, chewing] = chewing();
    let scaly_head = dressed(&shut_head, &chewing);
    let fields = [
        (scaly, smooth()),
        (scaly_shut, smooth()),
        (scaly_head, smooth()),
        (contoured([0.0; 2]), smooth()),
        (contoured([0.2, 1.3]), smooth()),
        (wrung, smooth()),
        (solid(), smooth()),
        (headed, smooth()),
        (snarling, smooth()),
        (chewing, smooth()),
        (strapped(), smooth()),
        (open, smooth()),
        (closing, smooth()),
        (spread, smooth()),
        (down, smooth()),
        (carved, smooth()),
        (hard, smooth()),
        (both, smooth()),
        (carved_shut, smooth()),
        (solid_clay(&arm, &folded), smooth()),
        (plated.clone(), smooth()),
        (plated, gouged),
        (arm.clone(), smooth()),
        (tortured(), smooth()),
        (folded, smooth()),
        (bony, smooth()),
        (plump, smooth()),
        (touching, smooth()),
        (uncovered(), smooth()),
        (arm, scarred),
    ];
    for (field, scars) in fields {
        compare(&card, field, scars);
    }
}

/// What a normal is measured from, less what is there without measuring one. The last number
/// of a point is how far around it.
const MEASURE_SHADER: &str = "
@group(1) @binding(0) var<storage, read> points: array<vec4f>;
@group(1) @binding(1) var<storage, read_write> distances: array<f32>;

@compute @workgroup_size(64)
fn probe(@builtin(global_invocation_id) id: vec3u) {
    count_all();
    if id.x < arrayLength(&points) {
        let p = points[id.x];
        let there = field_distance(p.xyz);
        clay_measure(p.xyz, p.w, flesh_near(p.xyz, 1.0).skin);
        distances[id.x] = field_distance(p.xyz) - there;
        clay_measured();
    }
}
";

/// To measure a normal, clay is looked at more broadly. It must stay as high as it is, or what
/// is buried under it, like the root of a claw, counts as the surface.
#[test]
fn clay_stays_as_high_while_a_normal_is_measured() {
    let Some(card) = Card::open() else {
        return;
    };
    let arm = clawed_arm().compile().unwrap();
    let mut carved = arm.clone();
    carved.set_clay(Some(sculpted(&arm)));
    let (plated, _) = plated();
    for field in [carved, sculpted_plates(&plated)] {
        let (middle, radius) = field.bounding_sphere();
        let mut points = Vec::new();
        for i in 0..4000 {
            let (x, y) = ((i % 80) as f32 / 40.0 - 1.0, (i / 80) as f32 / 25.0 - 1.0);
            let from = middle + radius * Vec3::new(x, y, 1.5);
            if let Some(p) = field.raycast(from, -Vec3::Z) {
                points.push(p.extend([2e-4, 1e-3][i % 2]).into());
            }
        }
        assert!(points.len() > 200, "{}", points.len());
        let none = ScarRelief::default();
        let off = run(&card, &field, &none, None, &points, true, MEASURE_SHADER);
        let most = off.iter().fold(0.0, |most: f32, off| most.max(off.abs()));
        assert!(most < 5e-4, "off by {most}");
    }
}

/// Skin that has moved a lot, over everything that stays where it is.
#[test]
fn they_agree_on_skin_that_moved() {
    let Some(card) = Card::open() else {
        return;
    };
    let armature = clawed_arm();
    let arm = armature.compile().unwrap();
    let mut skin = Skin::new(&armature, 1.0).unwrap();
    skin.advance(&arm, 1.0 / 60.0);
    let mut thrown = Pose::default();
    thrown.shift(Vec3::new(0.05, 0.12, 0.03));
    let thrown = armature.compile_posed(&thrown).unwrap();
    for _ in 0..3 {
        skin.advance(&thrown, 1.0 / 60.0);
    }
    let drift = Arc::new(skin.drift().unwrap());
    assert!(drift.most() > 0.01, "{}", drift.most());
    let (plated, gouged) = plated();
    let [shut, chewed] = chewing();
    let scaly = dressed(&shut, &chewed);
    let mut carved = arm.clone();
    carved.set_clay(Some(sculpted(&arm)));
    for (mut field, scars) in [
        (thrown, ScarRelief::default()),
        (plated, gouged),
        (carved, ScarRelief::default()),
        (headed(0.0), ScarRelief::default()),
        (headed(1.0), ScarRelief::default()),
        (chewed, ScarRelief::default()),
        (scaly, ScarRelief::default()),
        (tortured(), ScarRelief::default()),
    ] {
        let pressed = pressed(&field);
        field.set_drift(Some(drift.clone()));
        compare(&card, field.clone(), scars.clone());
        // On the floor as well, and then only that.
        field.set_press(Some(pressed));
        compare(&card, field.clone(), scars.clone());
        field.set_drift(None);
        compare(&card, field, scars);
    }
}

/// Looks right into the crook of an arm that was sculpted all along.
#[test]
fn they_agree_deep_in_a_bent_joint() {
    let Some(card) = Card::open() else {
        return;
    };
    let turn = Quat::from_rotation_y(1.0);
    let along = |x: f32| Vec3::new(-0.15, -0.05, 0.0) + turn * Vec3::X * x;
    let joint = |x: f32| Joint::new(along(x), 0.05, 0.02);
    let mut arm = Armature::new("shoulder", joint(-0.3));
    let root = arm.find("shoulder").unwrap();
    let elbow = arm.grow(root, "elbow", joint(0.0), Bone::default());
    arm.grow(elbow, "wrist", joint(0.3), Bone::default());
    let mut clay = Clay::new(arm.compile().unwrap());
    let strokes = [-4, -3, -2, -1, 0, 1, 2, 3, 4].map(|side| {
        let around = turn * Quat::from_rotation_x(0.35 * side as f32) * Vec3::Z * 0.05;
        let mut stroke = Scar::sculpting(Brush::Inflate, 0.03, 0.6);
        for i in 0..60 {
            stroke.extend(clay.bind(along(-0.28 + 0.56 * i as f32 / 59.0) + around));
        }
        stroke
    });
    clay.add(&strokes);
    let mut pose = Pose::default();
    pose.bend(elbow, Quat::from_rotation_y(-2.0));
    let mut bent = arm.compile_posed(&pose).unwrap();
    bent.set_clay(Some(Arc::new(clay)));
    compare(&card, bent, ScarRelief::default());
}

/// On a slanted floor that is a bit too high.
fn pressed(field: &Field) -> Arc<Press> {
    let (low, high) = field.bounding_box();
    // Nothing is hard in it.
    let bones = Armature::new("far", Joint::new(Vec3::Y * 9.0, 0.01, 0.0));
    let bones = bones.compile().unwrap();
    let press = (1..9).find_map(|i| {
        let floor = Floor {
            height: low.y + 0.1 * i as f32 * (high.y - low.y),
            tilt: [0.1, -0.2],
        };
        let press = Press::new(field, &bones, &floor, 1.0)?;
        (press.most() > 0.002).then_some(press)
    });
    Arc::new(press.expect("it touches the floor"))
}

/// Measures the same points with both.
fn compare(card: &Card, mut field: Field, scars: ScarRelief) {
    let (center, radius) = field.bounding_sphere();
    let steps = 20;
    let at = |i: usize| (i as f32 / (steps - 1) as f32 * 2.0 - 1.0) * radius;
    let on_scars = scars.points().iter().enumerate().map(|(i, point)| {
        let turn = i as f32;
        let out = Vec3::new(turn.sin(), turn.cos(), (turn * 0.7).sin());
        (point.position + out * 0.01).extend(0.0).into()
    });
    // Close to the skin where it was sculpted.
    let on_clay = (0..4000)
        .filter(|_| field.coat().is_some() && field.heads().is_empty())
        .filter_map(|i| {
            let turn = i as f32;
            let (x, y) = (
                -0.35 + 0.4 * (turn * 0.618).fract(),
                turn / 4000.0 * 0.5 - 0.3,
            );
            let p = field.raycast(Vec3::new(x, y, 1.0), -Vec3::Z)?;
            Some((p + Vec3::Z * 0.01 * turn.sin()).extend(0.0).into())
        });
    // Around the pieces that lie on it.
    let on_hide = field.hide().into_iter().flat_map(|hide| hide.tiles());
    let on_hide = on_hide.take(3000).enumerate().map(|(i, tile)| {
        let [a, b, c] = [0.618, 0.755, 0.57].map(|step| (i as f32 * step).fract() - 0.5);
        let [wide, long] = tile.look.half;
        let aside = tile.across * a * 2.4 * wide + tile.along * b * 2.4 * long;
        (tile.at + aside + tile.out * c * 0.02).extend(0.0).into()
    });
    let on_hide: Vec<[f32; 4]> = on_hide.collect();
    let on_plates = field.plates().iter().zip(field.shells());
    let on_plates = on_plates.filter(|(plate, clay)| plate.is_limb || clay.is_some());
    let on_plates = on_plates.flat_map(|(plate, _)| {
        (0..1500).map(move |i| {
            let [x, y, z] = [0.8191725, 0.6710436, 0.5497005]
                .map(|step: f64| (i as f64 * step).fract() as f32 - 0.5);
            let at = plate.on_sheet(Vec3::new(x, y, 0.0) * 2.0 * plate.radius);
            let p = plate.outside(at + Vec3::Z * z * 0.4 * plate.radius);
            p.extend(0.0).into()
        })
    });
    let in_mouths = field.heads().iter().flat_map(|head| {
        let place = head.posed;
        (0..8000).map(move |i| {
            let spread = |step: f64| (i as f64 * step).fract() as f32;
            let q = Vec3::new(
                0.5 * spread(0.8191725) - 0.25,
                0.7 * spread(0.6710436) - 0.6,
                0.4 + 0.7 * spread(0.5497005),
            );
            let p = place.origin + place.turn * q * place.length;
            p.extend(0.0).into()
        })
    });
    let points: Vec<[f32; 4]> = (0..steps * steps * steps)
        .map(|i| {
            let offset = Vec3::new(at(i % steps), at(i / steps % steps), at(i / steps / steps));
            (center + offset).extend(0.0).into()
        })
        .chain(on_scars)
        .chain(on_clay)
        .chain(on_hide)
        .chain(on_plates)
        .chain(in_mouths)
        .collect();
    let distances = shader_distances(card, &field, &scars, &points);
    field.set_joint_detail(Some(Arc::new(scars)));
    assert_eq!(distances.len(), points.len());
    for (point, shader) in points.iter().zip(distances) {
        let kernel = field
            .distance(Vec3::new(point[0], point[1], point[2]))
            .value;
        // Under a jaw, looking for the place on the mold rounds a little differently.
        let is_carried = field.coat().is_some() && !field.heads().is_empty();
        // So does it over a bend, more so where a joint holds on to what is sculpted on it.
        let is_bent = field.coat().is_some_and(|coat| !coat.is_still());
        let slack = match (is_carried, is_bent) {
            (true, _) => 4e-4,
            (_, true) => 3e-4,
            _ => 1e-4,
        };
        // Off the skin, looking for the place under clay rounds a little differently too.
        // Next to solid clay places go by faster there, and so does what is rounded.
        let coat = field.coat().map_or(0.0, |coat| match coat.stiff() {
            Some(_) => coat.stretch() / 1.3,
            None if is_bent => 1.5,
            None => 1.0,
        });
        let slack = slack + 0.01 * coat * kernel.abs();
        // Deep in a cheek, looking for where the skin was with the jaw shut does so as well.
        let is_deep = kernel < -0.01 && field.heads().iter().any(|head| head.mouth.is_some());
        let slack = slack + if is_deep { 0.05 * kernel.abs() } else { 0.0 };
        // Far from a solid limb, rounding can pick another piece of it that is as close.
        let has_limbs = field.plates().iter().any(|plate| plate.is_limb);
        let slack = slack + if has_limbs { 0.012 * kernel.abs() } else { 0.0 };
        // Away from a mouth the shader leaves the teeth out, and takes shorter steps.
        let has_teeth = field.heads().iter().any(|head| !head.teeth.is_empty());
        let is_left_out = has_teeth && kernel > 0.002 && shader > kernel;
        // Deep inside of what bends around solid clay, two places on the mold can be as
        // close, and rounding picks one of them.
        let is_torn = || {
            let is_solid = field.coat().is_some_and(|coat| coat.stiff().is_some());
            let ways = [Vec3::X, Vec3::Y, Vec3::Z].map(|way| [way, -way]);
            let near = ways.as_flattened().iter().map(|way| {
                let p = Vec3::new(point[0], point[1], point[2]) + 1e-3 * way;
                field.distance(p).value
            });
            let (low, high) =
                near.fold((kernel, kernel), |(low, high), d| (low.min(d), high.max(d)));
            is_solid && kernel < -0.005 && (low - slack..high + slack).contains(&shader)
        };
        // Where a limb folds shut, clay belongs to whichever side is nearer on the mold. Right
        // on the crease rounding picks one of them.
        let is_on_crease = || {
            let ways = [Vec3::X, Vec3::Y, Vec3::Z].map(|way| [way, -way]);
            let near = ways.as_flattened().iter().map(|way| {
                let p = Vec3::new(point[0], point[1], point[2]) + 1e-4 * way;
                field.distance(p).value
            });
            let (low, high) =
                near.fold((kernel, kernel), |(low, high), d| (low.min(d), high.max(d)));
            let jumps = high - low > 1e-3;
            field.coat().is_some() && jumps && (low - slack..high + slack).contains(&shader)
        };
        assert!(
            is_left_out || (kernel - shader).abs() < slack || is_torn() || is_on_crease(),
            "at {point:?} the kernel says {kernel} and the shader says {shader}"
        );
    }
}

/// A shaped arm that is bent hard, with a muscle over the elbow and a head at the end.
fn stretching() -> Field {
    let (arm, pose) = stretching_arm();
    arm.compile_posed(&pose).unwrap()
}

fn stretching_arm() -> (Armature, Pose) {
    let spokes = 9;
    let numbers = (0..7 * spokes).map(|i| 1.0 + 0.1 * (i as f32 * 0.7).sin());
    let contour = Contour::new(numbers.collect(), spokes).unwrap();
    let bone = |from: f32| Bone {
        shaped: Some(Shaped {
            contour: contour.clone(),
            span: [from / 2.0, (from + 1.0) / 2.0],
        }),
        ..Bone::default()
    };
    let joint = |x: f32, radius| Joint::new(Vec3::X * x, radius, 0.0);
    let mut arm = Armature::new("shoulder", joint(-0.4, 0.09));
    let elbow = arm.grow(Armature::ROOT, "elbow", joint(0.0, 0.08), bone(0.0));
    let wrist = arm.grow(elbow, "wrist", joint(0.4, 0.06), bone(1.0));
    arm.grow(wrist, "nose", joint(0.6, 0.02), Bone::default());
    arm.add_head(Head {
        name: "head".into(),
        home: "nose".into(),
        map: deer_map(),
        overhang: Head::OVERHANG,
        up: Vec3::Y,
        softness: 0.12,
        mouth: None,
    });
    let flesh = arm.compile().unwrap();
    let ends = [-0.3, 0.2].map(|x| flesh.settle_at_rest(Vec3::new(x, 0.0, 0.07)));
    let mut strap = Strap::between("m", &flesh, ends).unwrap();
    strap.bulges[0].radius = 0.03;
    arm.add_strap(strap);
    let mut pose = Pose::default();
    pose.bend(elbow, Quat::from_rotation_z(1.7));
    pose.bend(wrist, Quat::from_rotation_y(0.8));
    (arm, pose)
}

/// The same arm, whose elbow and wrist both twist the flesh between them.
fn wound_arm() -> Field {
    let (mut arm, _) = stretching_arm();
    let [elbow, wrist] = ["elbow", "wrist"].map(|name| arm.find(name).unwrap());
    let turning = Turning::Hinge {
        way: 0.0,
        range: [-2.0, 2.0],
        give: [0.0; 2],
        twist: Turning::even(1.5),
        follows: false,
    };
    arm.set_turning(elbow, turning);
    assert!(arm.wrings_beyond(elbow));
    let mut pose = Pose::default();
    pose.bend(
        elbow,
        Quat::from_rotation_z(0.6) * Quat::from_rotation_x(1.2),
    );
    pose.bend(wrist, Quat::from_rotation_x(0.7));
    arm.compile_posed(&pose).unwrap()
}

/// Thick muscles on the same arm, which has fingers that only touch each other.
fn muscled_arm() -> Field {
    let (mut arm, _) = stretching_arm();
    let [elbow, wrist] = ["elbow", "wrist"].map(|name| arm.find(name).unwrap());
    // The elbow is a muscle's belly here, which no pose can turn.
    let mut pose = Pose::default();
    pose.bend(wrist, Quat::from_rotation_y(0.9));
    arm.add_muscle(elbow, wrist, 1.4);
    for y in [-0.025, 0.025] {
        let root = Joint::new(Vec3::new(0.55, y, 0.0), 0.02, 0.02);
        let root = arm.grow(wrist, format!("root{y}"), root, Bone::default());
        let tip = Joint::new(Vec3::new(0.8, y, 0.0), 0.02, 0.0);
        arm.grow(root, format!("tip{y}"), tip, Bone::default());
    }
    assert!(arm.compile().unwrap().groups().len() > 1);
    arm.compile_posed(&pose).unwrap()
}

/// Skin that bends as one piece. The way back to rest is found in small steps, so the two
/// round a little differently, and where a crease ends they can pick another side of it.
#[test]
fn stretched_skin_agrees() {
    let Some(card) = Card::open() else {
        return;
    };
    let field = stretching();
    assert!(field.one_skin().is_some());
    let mut carved = field.clone();
    let clay = {
        let (rest, mut stroke) = (field.one_skin().unwrap().rest().clone(), Vec::new());
        for i in 0..20 {
            let from = Vec3::new(-0.2 + 0.02 * i as f32, 0.02, 1.0);
            stroke.extend(rest.raycast(from, -Vec3::Z));
        }
        let mut clay = Clay::new(rest);
        let mut sculpt = Scar::sculpting(Brush::Clay, 0.04, 0.8);
        for p in stroke {
            sculpt.extend(clay.bind(p));
        }
        clay.add(&[sculpt]);
        Arc::new(clay)
    };
    carved.set_clay(Some(clay));
    let solid = solid_clay(field.one_skin().unwrap().rest(), &field);
    let mut swung = carved.clone();
    let (arm, mut pose) = stretching_arm();
    let mut skin = Skin::new(&arm, 1.0).unwrap();
    pose.shift(Vec3::new(-0.05, -0.08, 0.0));
    skin.advance(&arm.compile_posed(&pose).unwrap(), 1.0 / 60.0);
    for _ in 0..3 {
        skin.advance(&field, 1.0 / 60.0);
    }
    let drift = skin.drift().unwrap();
    assert!(drift.most() > 0.01, "{}", drift.most());
    swung.set_drift(Some(Arc::new(drift)));
    let mut flat = carved.clone();
    flat.set_press(Some(pressed(&flat)));
    let muscled = muscled_arm();
    let (center, radius) = field.bounding_sphere();
    for (name, field) in [
        ("bent", field),
        ("muscled", muscled),
        ("wound", wound_arm()),
        ("carved", carved),
        ("swung", swung),
        ("solid", solid),
        ("on the floor", flat),
    ] {
        let points: Vec<[f32; 4]> = (0..12_000)
            .map(|i| {
                let spread = |by: f64| (f64::from(i) * by).fract() as f32 * 2.0 - 1.0;
                let q = Vec3::new(spread(0.8191725), spread(0.6710436), spread(0.5497005));
                (center + q * radius * Vec3::new(1.0, 1.0, 0.5))
                    .extend(0.0)
                    .into()
            })
            .collect();
        let scars = ScarRelief::default();
        for is_mapped in [false, true] {
            let shader = probe(&card, &field, &scars, &points, is_mapped);
            let mut far_off = Vec::new();
            for (point, shader) in points.iter().zip(shader) {
                let kernel = field
                    .distance(Vec3::new(point[0], point[1], point[2]))
                    .value;
                // Far off, the kernel is content with something in front of the skin.
                let is_far = kernel > field.one_skin().unwrap().far() && shader > kernel;
                if !is_far && (kernel - shader).abs() > 3e-4 + 0.02 * kernel.abs() {
                    far_off.push((point, kernel, shader));
                }
            }
            let share = far_off.len() as f32 / points.len() as f32;
            assert!(
                share < 0.003,
                "{name}, map {is_mapped}, {share}: {:?}",
                &far_off[..far_off.len().min(12)]
            );
        }
    }
}

/// Differences between places close together make the shading, so they have to be right too.
#[test]
fn stretched_skin_is_not_grainy() {
    let Some(card) = Card::open() else {
        return;
    };
    const H: f32 = 1e-3;
    let around = [
        Vec3::new(1.0, -1.0, -1.0),
        Vec3::new(-1.0, -1.0, 1.0),
        Vec3::new(-1.0, 1.0, -1.0),
        Vec3::ONE,
    ];
    let field = stretching();
    let (center, radius) = field.bounding_sphere();
    let rays = (0..1500).map(|i| {
        let spread = |by: f64| (f64::from(i) * by).fract() as f32 * 2.0 - 1.0;
        center + Vec3::new(spread(0.8191725), spread(0.6710436), 2.0) * radius
    });
    let hits: Vec<Vec3> = rays
        .filter_map(|from| field.raycast(from, -Vec3::Z))
        .collect();
    assert!(hits.len() > 100);
    let corners = hits.iter().flat_map(|hit| around.map(|k| *hit + k * H));
    let points: Vec<[f32; 4]> = corners.map(|p| p.extend(0.0).into()).collect();
    let kernel: Vec<f32> = points
        .iter()
        .map(|p| field.distance(Vec3::new(p[0], p[1], p[2])).value)
        .collect();
    let normals = |distances: &[f32]| -> Vec<Vec3> {
        let four = distances.as_chunks::<4>().0.iter();
        let slope = |four: &[f32; 4]| around.iter().zip(four).map(|(k, d)| *k * *d).sum::<Vec3>();
        four.map(|four| slope(four).normalize_or_zero()).collect()
    };
    let scars = ScarRelief::default();
    for is_mapped in [false, true] {
        let shader = probe(&card, &field, &scars, &points, is_mapped);
        let normals = normals(&kernel).into_iter().zip(normals(&shader));
        let mut off: Vec<f32> = normals.map(|(a, b)| a.angle_between(b)).collect();
        off.sort_by(f32::total_cmp);
        let at = |share: f32| off[(share * (off.len() - 1) as f32) as usize];
        assert!(at(0.97) < 0.02, "map {is_mapped}, {} {}", at(0.5), at(0.97));
    }
}

#[test]
fn everything_that_draws_counts_first() {
    let shaders = [
        include_str!("../src/shaders/viewport.wgsl"),
        include_str!("../src/shaders/mapping.wgsl"),
        PROBE_SHADER,
        PAINT_SHADER,
    ];
    for shader in shaders {
        let starts = shader.split("@fragment").skip(1);
        for start in starts.chain(shader.split("@compute").skip(1)) {
            let (_, body) = start.split_once("{\n").unwrap();
            assert!(
                body.trim_start().starts_with("count_all();"),
                "`count_all` has to come first, or there is nothing to see:{start:.200}"
            );
        }
    }
}
