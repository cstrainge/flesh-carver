//! Runs the shader's distance function next to the kernel's.

use std::sync::Arc;

use flesh_kernel::{CrossSection, Field, Part, Pose, Quat, Scar, ScarRelief, TaperedCapsule, Vec3};
use flesh_viewport::{FIELD_SHADER, Gpu, ScarBuffers, Segment, clawed_arm};
use wgpu::util::DeviceExt;

const PROBE_SHADER: &str = "
@group(1) @binding(0) var<storage, read> points: array<vec4f>;
@group(1) @binding(1) var<storage, read_write> distances: array<f32>;

@compute @workgroup_size(64)
fn probe(@builtin(global_invocation_id) id: vec3u) {
    if id.x < arrayLength(&points) {
        distances[id.x] = field_distance(points[id.x].xyz);
    }
}
";

fn shader_distances(gpu: &Gpu, field: &Field, scars: &ScarRelief, points: &[[f32; 4]]) -> Vec<f32> {
    let device = &gpu.device;
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: None,
        source: wgpu::ShaderSource::Wgsl(format!("{FIELD_SHADER}{PROBE_SHADER}").into()),
    });
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: None,
        layout: None,
        module: &shader,
        entry_point: Some("probe"),
        compilation_options: Default::default(),
        cache: None,
    });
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
    let scars = ScarBuffers::new(device, scars);
    let segments = input(bytemuck::cast_slice(&segments));
    let points_in = input(bytemuck::cast_slice(points));
    let group = |index, buffers: &[(u32, &wgpu::Buffer)]| {
        let entries: Vec<_> = buffers
            .iter()
            .map(|(binding, buffer)| wgpu::BindGroupEntry {
                binding: *binding,
                resource: buffer.as_entire_binding(),
            })
            .collect();
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(index),
            entries: &entries,
        })
    };
    let shape = group(0, &[(0, &segments), (2, &scars.chunks), (3, &scars.points)]);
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

/// Two crossing bones with every section control turned up, plus a lone sphere.
fn tortured() -> Field {
    let part = |name: &str, capsule, softness| Part {
        name: name.into(),
        rest: capsule,
        posed: capsule,
        softness,
        detail: None,
        is_muscle: false,
    };
    let bone =
        |along: Vec3, sections| TaperedCapsule::new(-along, along, 0.2, 0.08, Vec3::Z, sections);
    let shaped = CrossSection::new;
    let across = [shaped(2.0, 1.0, 0.0), shaped(0.5, 0.2, 1.0)];
    let upright = [CrossSection::ROUND, shaped(1.5, 0.6, 0.5)];
    let ball = TaperedCapsule::sphere(Vec3::splat(0.4), 0.2);
    Field::new(vec![
        part("across", bone(Vec3::X, across), 0.0),
        part("upright", bone(Vec3::Y, upright), 0.25),
        part("ball", ball, 0.0),
    ])
}

#[test]
fn shader_and_kernel_agree() {
    let gpu = match Gpu::open(&wgpu::Instance::default(), None) {
        Ok(gpu) => gpu,
        Err(error) => {
            eprintln!("SKIPPED, no graphics device: {error}");
            return;
        }
    };
    let (armature, joints) = clawed_arm();
    let arm = armature.compile().unwrap();
    let elbow = joints.hinges[0];
    let mut shut = Pose::default();
    shut.bend(
        elbow.joint,
        Quat::from_axis_angle(elbow.axis, elbow.range[1]),
    );
    let folded = armature.compile_posed(&shut).unwrap();
    assert!(folded.folds().iter().any(Option::is_some));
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
    for (mut field, scars) in [
        (arm.clone(), smooth()),
        (tortured(), smooth()),
        (folded, smooth()),
        (arm, scarred),
    ] {
        let (center, radius) = field.bounding_sphere();
        let steps = 20;
        let at = |i: usize| (i as f32 / (steps - 1) as f32 * 2.0 - 1.0) * radius;
        let on_scars = scars.points().iter().enumerate().map(|(i, point)| {
            let turn = i as f32;
            let out = Vec3::new(turn.sin(), turn.cos(), (turn * 0.7).sin());
            (point.position + out * 0.01).extend(0.0).into()
        });
        let points: Vec<[f32; 4]> = (0..steps * steps * steps)
            .map(|i| {
                let offset = Vec3::new(at(i % steps), at(i / steps % steps), at(i / steps / steps));
                (center + offset).extend(0.0).into()
            })
            .chain(on_scars)
            .collect();
        let distances = shader_distances(&gpu, &field, &scars, &points);
        field.set_joint_detail(Some(Arc::new(scars)));
        assert_eq!(distances.len(), points.len());
        for (point, shader) in points.iter().zip(distances) {
            let kernel = field
                .distance(Vec3::new(point[0], point[1], point[2]))
                .value;
            assert!(
                (kernel - shader).abs() < 1e-4,
                "at {point:?} the kernel says {kernel} and the shader says {shader}"
            );
        }
    }
}
