//! Pulls joints of the sample arm and times that.
use super::*;
use flesh_creature::Document;
use flesh_kernel::{Follow, Vec3};

#[test]
#[ignore = "only looks and measures"]
fn tug() {
    let folder = std::env::var("TUG").unwrap();
    let only = std::env::var("ONLY").unwrap_or_default();
    let path = format!("{folder}/base.flesh");
    std::fs::write(&path, include_str!("../../../../samples/arm.flesh")).unwrap();
    // Each is a joint, a letter for the way, and how far in centimeters.
    let pulls: Vec<(String, String, f32)> = only
        .split(',')
        .map(|pull| {
            let parts: Vec<&str> = pull.split('_').collect();
            let n = parts.len();
            (
                parts[..n - 2].join("_"),
                parts[n - 2].to_owned(),
                parts[n - 1].parse::<f32>().unwrap() * 0.01,
            )
        })
        .collect();
    let mut renderer = None;
    let gpu = crate::Gpu::open(&wgpu::Instance::default(), None).unwrap();
    shoot(
        &gpu,
        &mut renderer,
        &Studio::open(Document::open(path.as_ref()).unwrap()).unwrap(),
        &format!("{folder}/base.ppm"),
    );
    let mut shots = vec!["base.ppm".to_owned()];
    for (name, way, far) in &pulls {
        let far = *far;
        let mut studio = Studio::open(Document::open(path.as_ref()).unwrap()).unwrap();
        let handle = studio.handle_named(name).unwrap();
        let at = studio.handles[handle].position;
        // Across the hand, toward the little finger.
        let way = match &**way {
            "d" => Vec3::new(0.55, -0.83, 0.0),
            "u" => Vec3::new(-0.55, 0.83, 0.0),
            "o" => Vec3::new(0.79, 0.6, 0.0),
            _ => Vec3::new(-0.79, -0.6, 0.0),
        }
        .normalize();
        let label = format!(
            "{name}{}{far}",
            if way.x > 0.7 {
                "o"
            } else if way.x > 0.0 {
                "d"
            } else {
                "u"
            }
        );
        let camera = OrbitCamera::framing(studio.flesh.bounding_sphere());
        let mut camera = camera;
        (camera.yaw, camera.pitch) = (0.0, 0.0);
        let ray = |p: Vec3| (p - camera.eye()).normalize();
        studio.grab(handle, &camera, ray(at), Tool::Stretch);
        let start = std::time::Instant::now();
        let mut worst = 0.0f32;
        for i in 1..=10 {
            let step = std::time::Instant::now();
            studio.pull(
                camera.eye(),
                ray(at + way * far * i as f32 / 10.0),
                Follow::Limb,
            );
            worst = worst.max(step.elapsed().as_secs_f32() * 1e3);
        }
        let each = start.elapsed().as_secs_f32() * 100.0;
        let step = std::time::Instant::now();
        studio.drop_joint();
        println!(
            "{name}: {each:.0} ms each, worst {worst:.0}, letting go {:.0}",
            step.elapsed().as_secs_f32() * 1e3
        );
        shots.push(format!("{label}.ppm"));
        shoot(
            &gpu,
            &mut renderer,
            &studio,
            &format!("{folder}/{label}.ppm"),
        );
        let text = studio.contents().unwrap();
        std::fs::write(format!("{folder}/{name}.flesh"), &text[0]).unwrap();
    }
    std::fs::write(format!("{folder}/shots"), shots.join(" ")).unwrap();
}

/// With one renderer for all, because it takes long to get ready.
fn shoot(gpu: &crate::Gpu, renderer: &mut Option<crate::Renderer>, studio: &Studio, to: &str) {
    let start = std::time::Instant::now();
    let renderer =
        renderer.get_or_insert_with(|| crate::Renderer::new(gpu, crate::SNAPSHOT, studio));
    renderer.load(gpu, studio);
    let loaded = start.elapsed();
    let var = |name: &str, or: f32| std::env::var(name).map_or(or, |v| v.parse().unwrap());
    let size = [512, 432];
    let frame = crate::Frame {
        camera: OrbitCamera {
            target: Vec3::new(0.31, 0.26, 0.06),
            yaw: var("YAW", 0.3),
            pitch: var("PITCH", 0.25),
            distance: var("AWAY", 0.55),
        },
        size,
        samples: 1,
        show_bones: std::env::var("BONES").is_ok(),
        bone_strength: 0.7,
        lit_bone: None,
        hot_handle: None,
        tool: Tool::Stretch,
        ground: None,
    };
    let pixels = crate::pixels(gpu, renderer, &frame).unwrap();
    let mut file = format!("P6 {} {} 255\n", size[0], size[1]).into_bytes();
    file.extend(pixels.chunks(4).flat_map(|p| [p[0], p[1], p[2]]));
    std::fs::write(to, file).unwrap();
    println!("drawn: load {loaded:?}, all {:?}", start.elapsed());
}
