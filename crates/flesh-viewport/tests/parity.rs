//! Runs the shader's distance function next to the kernel's.

use flesh_kernel::{CrossSection, Field, Part, TaperedCapsule, Vec3};
use flesh_viewport::{FIELD_SHADER, Gpu, Segment, clawed_arm};
use wgpu::util::DeviceExt;

const PROBE_SHADER: &str = "
@group(0) @binding(1) var<storage, read> points: array<vec4f>;
@group(0) @binding(2) var<storage, read_write> distances: array<f32>;

@compute @workgroup_size(64)
fn probe(@builtin(global_invocation_id) id: vec3u) {
    if id.x < arrayLength(&points) {
        distances[id.x] = field_distance(points[id.x].xyz);
    }
}
";

fn shader_distances(gpu: &Gpu, field: &Field, points: &[[f32; 4]]) -> Vec<f32> {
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
    let segments: Vec<Segment> = field.parts().iter().map(Segment::from).collect();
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
    let buffers = [
        &input(bytemuck::cast_slice(&segments)),
        &input(bytemuck::cast_slice(points)),
        &result,
    ];
    let entries: Vec<_> = (0..)
        .zip(buffers)
        .map(|(binding, buffer)| wgpu::BindGroupEntry {
            binding,
            resource: buffer.as_entire_binding(),
        })
        .collect();
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &pipeline.get_bind_group_layout(0),
        entries: &entries,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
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
    for field in [clawed_arm(), tortured()] {
        let (center, radius) = field.bounding_sphere();
        let steps = 20;
        let at = |i: usize| (i as f32 / (steps - 1) as f32 * 2.0 - 1.0) * radius;
        let points: Vec<[f32; 4]> = (0..steps * steps * steps)
            .map(|i| {
                let offset = Vec3::new(at(i % steps), at(i / steps % steps), at(i / steps / steps));
                (center + offset).extend(0.0).into()
            })
            .collect();
        let distances = shader_distances(&gpu, &field, &points);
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
