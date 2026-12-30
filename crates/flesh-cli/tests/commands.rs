//! Runs commands the way a build script does, on real files.

use std::{
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
};

const IMP: &str = "\
creature imp {
  params { size = 1 [0.5 .. 2] }
  sliders { bulky { spine.radius *= 1.5 } }
  anatomy {
    bone spine {
      points = [(0, 0, 0), (0, 0.5 * size, 0), (0, size, 0)]
      radius = [0.1, 0.12, 0.1]
      softness = 0.05
    }
  }
}
";

/// An empty folder that is gone when the test ends.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("flesh-cli-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn at(&self, name: &str) -> String {
        self.0.join(name).display().to_string()
    }

    fn write(&self, name: &str, text: &str) -> String {
        fs::write(self.0.join(name), text).unwrap();
        self.at(name)
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.0.join(name)).unwrap()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[track_caller]
fn ends_with(code: u8, args: &[&str]) {
    let ended = flesh_cli::run(args.iter().map(ToString::to_string)).expect("it is a command");
    // Exit codes can be printed but not compared.
    let [ended, code] = [ended, ExitCode::from(code)].map(|code| format!("{code:?}"));
    assert_eq!(ended, code, "{args:?}");
}

fn height(obj: &str) -> f32 {
    let points = obj.lines().filter_map(|line| line.strip_prefix("v "));
    let y = points.map(|p| p.split(' ').nth(1).unwrap().parse::<f32>().unwrap());
    y.fold(f32::MIN, f32::max)
}

#[test]
fn what_is_no_command_is_left_to_the_window() {
    for args in [vec![], vec!["imp.flesh"], vec!["--shot", "imp.png"]] {
        let args = args.into_iter().map(str::to_owned);
        assert!(flesh_cli::run(args).is_none());
    }
}

#[test]
fn a_slider_moves_for_one_export_and_the_creature_stays() {
    let folder = Folder::new("slider");
    let imp = folder.write("imp.flesh", IMP);
    ends_with(0, &["export", &imp, "--format", "obj", "--lod", "2"]);
    let tall = folder.at("build/tall.obj");
    ends_with(
        0,
        &[
            "export", &imp, "--set", "size=2", "--lod", "2", "--out", &tall,
        ],
    );
    let grown = height(&folder.read("build/tall.obj")) - height(&folder.read("imp.obj"));
    assert!((grown - 1.0).abs() < 0.05, "{grown}");
    assert_eq!(folder.read("imp.flesh"), IMP);
}

#[test]
fn the_same_creature_gives_the_same_files() {
    let folder = Folder::new("same");
    let imp = folder.write("imp.flesh", IMP);
    for out in ["a", "b"] {
        let out = folder.at(out);
        ends_with(
            0,
            &["export", &imp, "--out-dir", &out, "--texture-size", "64"],
        );
    }
    let files = |folder: &Path| {
        let files = fs::read_dir(folder).unwrap();
        let mut files: Vec<_> = files.map(|file| file.unwrap().file_name()).collect();
        files.sort();
        files
    };
    let [a, b] = ["a", "b"].map(|name| folder.0.join(name));
    assert_eq!(files(&a), [".flesh-carver.json", "imp.fbx", "imp_textures"]);
    assert!(fs::read(a.join("imp.fbx")).unwrap() == fs::read(b.join("imp.fbx")).unwrap());
    let [a, b] = [a, b].map(|folder| folder.join("imp_textures"));
    assert!(files(&a).len() > 5);
    assert_eq!(files(&a), files(&b));
    for file in files(&a) {
        assert!(
            fs::read(a.join(&file)).unwrap() == fs::read(b.join(&file)).unwrap(),
            "{file:?}"
        );
    }
}

#[test]
fn one_bad_creature_fails_the_run_but_not_the_others() {
    let folder = Folder::new("bad");
    folder.write("a.flesh", "creature a {");
    folder.write("b.flesh", IMP);
    let out = folder.at("out");
    let all = folder.at("");
    ends_with(
        1,
        &[
            "export",
            &all,
            "--out-dir",
            &out,
            "--format",
            "obj",
            "--lod",
            "2",
        ],
    );
    assert!(!folder.0.join("out/a.obj").exists());
    assert!(folder.0.join("out/b.obj").exists());
    ends_with(1, &["check", &all]);
    ends_with(0, &["check", &folder.at("b.flesh")]);
}

#[test]
fn a_creature_that_does_not_exist_is_not_made_up() {
    let folder = Folder::new("missing");
    let typo = folder.at("ipm.flesh");
    for command in ["export", "info", "check"] {
        ends_with(1, &[command, &typo]);
    }
    ends_with(1, &["set", &typo, "--in-place"]);
    assert_eq!(fs::read_dir(&folder.0).unwrap().count(), 0);
}

#[test]
fn what_would_be_left_out_is_a_failure_if_strict() {
    let folder = Folder::new("strict");
    let imp = folder.write("imp.flesh", &IMP.replace("imp {", "imp : base_gone {"));
    let out = folder.at("imp.obj");
    ends_with(1, &["export", &imp, "--out", &out, "--strict"]);
    assert!(!Path::new(&out).exists());
    ends_with(0, &["export", &imp, "--out", &out, "--lod", "2"]);
}

#[test]
fn set_saves_sliders_and_a_pose_in_another_file() {
    let folder = Folder::new("set");
    let imp = folder.write("imp.flesh", IMP);
    let big = folder.at("made/big.flesh");
    let args = ["set", &imp, "size=1.5", "bulky=0.5", "--turn"];
    ends_with(0, &[&args[..], &["spine.1=0,0,30", "--out", &big]].concat());
    assert_eq!(folder.read("imp.flesh"), IMP);

    let document = flesh_creature::Document::open(Path::new(&big)).unwrap();
    let sliders = document.slider_settings();
    let value = |name: &str| sliders.iter().find(|s| s.name == name).unwrap().value;
    assert_eq!([value("size"), value("bulky")], [1.5, 0.5]);
    let (joint, turn) = &document.carving().turns[0];
    assert_eq!(joint, "spine.1");
    let angle = turn.to_scaled_axis().z.to_degrees();
    assert!((angle - 30.0).abs() < 0.1, "{angle}");

    // And back to rest.
    ends_with(0, &["set", &big, "--relax", "--in-place"]);
    let document = flesh_creature::Document::open(Path::new(&big)).unwrap();
    assert!(document.carving().turns.is_empty());
}

#[test]
fn set_replaces_nothing_by_accident() {
    let folder = Folder::new("replace");
    let imp = folder.write("imp.flesh", IMP);
    let other = folder.write("other.flesh", "creature other {}");
    ends_with(2, &["set", &imp, "size=2"]);
    ends_with(1, &["set", &imp, "size=2", "--out", &other]);
    ends_with(1, &["set", &imp, "size=2", "--out", &imp, "--force"]);
    assert_eq!(folder.read("imp.flesh"), IMP);
    assert_eq!(folder.read("other.flesh"), "creature other {}");
    ends_with(0, &["set", &imp, "size=2", "--out", &other, "--force"]);
    assert!(folder.read("other.flesh").contains("size = 2"));
}

#[test]
fn a_wrong_slider_or_joint_changes_nothing() {
    let folder = Folder::new("wrong");
    let imp = folder.write("imp.flesh", IMP);
    for change in [
        ["sise=1", "--strict"],
        ["size=3", "--strict"],
        ["--turn", "tail.1=0,0,9"],
    ] {
        ends_with(1, &[&["set", &*imp, "--in-place"][..], &change].concat());
    }
    ends_with(1, &["export", &imp, "--set", "size=3"]);
    assert_eq!(folder.read("imp.flesh"), IMP);
    assert_eq!(fs::read_dir(&folder.0).unwrap().count(), 1);
}

#[test]
fn a_command_that_makes_no_sense_says_so_before_any_work() {
    let folder = Folder::new("usage");
    let imp = folder.write("imp.flesh", IMP);
    let twin = folder.at("twin");
    fs::create_dir(&twin).unwrap();
    let twin = folder.write("twin/imp.flesh", IMP);
    let out = folder.at("out");
    for args in [
        &["export"][..],
        &["export", &imp, "--quads"],
        &["export", &imp, "--set", "size"],
        &["export", &imp, "--out", "imp.stl"],
        &["export", &imp, "--lod", "1"],
        &["export", &imp, &twin, "--out", "imp.fbx"],
        &["export", &imp, &twin, "--out-dir", &out],
        &["set", &imp, "--turn", "spine.1=90", "--in-place"],
        &["info"],
        &["check", "--all"],
    ] {
        ends_with(2, args);
    }
    assert!(!Path::new(&out).exists());
}

const TABLE: &str = "name,size,bulky\nshort,0.5,\ntall,2,1\nplain,,\n";

#[test]
fn a_table_makes_a_file_for_each_row() {
    let folder = Folder::new("table");
    let imp = folder.write("imp.flesh", IMP);
    let table = folder.write("crowd.csv", TABLE);
    let out = folder.at("out");
    let args = ["export", &imp, "--variants", &table, "--out-dir", &out];
    ends_with(0, &[&args[..], &["--format", "obj", "--lod", "2"]].concat());
    let [short, tall, plain] =
        ["short", "tall", "plain"].map(|name| height(&folder.read(&format!("out/{name}.obj"))));
    assert!(
        short + 0.4 < plain && plain + 0.9 < tall,
        "{short} {plain} {tall}"
    );

    // One at a time or many at once, they are the same.
    let again = folder.at("again");
    let args = ["export", &imp, "--variants", &table, "--out-dir", &again];
    let rest = ["--format", "obj", "--lod", "2", "--jobs", "1"];
    ends_with(0, &[&args[..], &rest].concat());
    for name in ["short", "tall", "plain"] {
        let [a, b] = ["out", "again"].map(|out| folder.read(&format!("{out}/{name}.obj")));
        assert!(a == b, "{name}");
    }
}

#[test]
fn only_what_changed_is_made_again() {
    let folder = Folder::new("changed");
    let imp = folder.write("imp.flesh", IMP);
    let table = folder.write("crowd.csv", "name,size\nshort,0.5\ntall,2\n");
    let out = folder.at("out");
    let export = |more: &[&str]| {
        let args = ["export", &imp, "--variants", &table, "--out-dir", &out];
        let rest = ["--format", "obj", "--lod", "2"];
        ends_with(0, &[&args[..], &rest, more].concat());
    };
    let names = ["short", "tall"];
    // A mark of the same length shows whether a file was written again.
    let mark = || {
        for name in names {
            let file = format!("out/{name}.obj");
            let text = folder.read(&file).replacen('#', "!", 1);
            folder.write(&file, &text);
        }
    };
    let made = || names.map(|name| folder.read(&format!("out/{name}.obj")).starts_with('#'));

    export(&[]);
    mark();
    export(&[]);
    assert_eq!(made(), [false; 2]);

    folder.write("crowd.csv", "name,size\nshort,0.6\ntall,2\n");
    export(&[]);
    assert_eq!(made(), [true, false]);

    mark();
    fs::remove_file(folder.0.join("out/tall.obj")).unwrap();
    export(&[]);
    assert_eq!(made(), [false, true]);

    mark();
    folder.write("imp.flesh", &IMP.replace("0.12", "0.13"));
    export(&[]);
    assert_eq!(made(), [true; 2]);

    mark();
    export(&["--rebuild"]);
    assert_eq!(made(), [true; 2]);
}

#[test]
fn a_change_in_what_it_inherits_counts() {
    let folder = Folder::new("inherits");
    folder.write(
        "base_imp.flesh",
        &IMP.replace("creature imp", "creature base_imp"),
    );
    let imp = folder.write("imp.flesh", "creature imp : base_imp {\n}\n");
    let out = folder.at("out");
    let args = [
        "export",
        &imp,
        "--out-dir",
        &out,
        "--format",
        "obj",
        "--lod",
        "2",
    ];
    ends_with(0, &args);
    let before = height(&folder.read("out/imp.obj"));
    let base = folder
        .read("base_imp.flesh")
        .replace("size = 1 ", "size = 1.5 ");
    folder.write("base_imp.flesh", &base);
    ends_with(0, &args);
    assert!(height(&folder.read("out/imp.obj")) > before + 0.4);
}

#[test]
fn a_table_with_a_mistake_makes_nothing() {
    let folder = Folder::new("mistake");
    let imp = folder.write("imp.flesh", IMP);
    let out = folder.at("out");
    for (code, table) in [
        (2, "name,size\na,1\nA,2\n"),
        (2, "name,size\na,big\n"),
        (2, "name\n../a\n"),
        (1, "name,sise\na,1\n"),
    ] {
        let table = folder.write("crowd.csv", table);
        ends_with(
            code,
            &["export", &imp, "--variants", &table, "--out-dir", &out],
        );
    }
    assert!(!Path::new(&out).exists());
}

#[test]
fn a_print_is_as_large_as_asked() {
    let folder = Folder::new("print");
    let imp = folder.write("imp.flesh", IMP);
    ends_with(0, &["print", &imp, "--size", "40"]);
    let stl = fs::read(folder.0.join("imp.stl")).unwrap();
    let number = |at: usize| f32::from_le_bytes(stl[at..at + 4].try_into().unwrap());
    // After the 84 bytes of the header, every triangle has 50: its normal and three corners.
    let triangles = (84..stl.len()).step_by(50);
    let z = triangles.flat_map(|at| [1, 2, 3].map(|corner| number(at + corner * 12 + 8)));
    let [low, high] = z.fold([f32::MAX, f32::MIN], |[low, high], z| {
        [low.min(z), high.max(z)]
    });
    assert!(
        low.abs() < 0.1 && (high - 40.0).abs() < 0.5,
        "{low} to {high}"
    );
    ends_with(2, &["print", &imp, "--size", "wide"]);
}

#[test]
fn a_long_print_leaves_a_folder_of_just_its_own_pieces() {
    let folder = Folder::new("pieces");
    let imp = folder.write("imp.flesh", IMP);
    let pieces = || fs::read_dir(folder.0.join("imp_pieces")).unwrap().count();
    ends_with(0, &["print", &imp, "--size", "60", "--pieces", "20"]);
    let many = pieces();
    ends_with(0, &["print", &imp, "--size", "60", "--pieces", "40"]);
    assert!(many > pieces() && pieces() > 1, "{many}, then {}", pieces());
}

#[test]
fn an_export_is_as_large_as_the_real_creature() {
    let folder = Folder::new("real");
    let imp = folder.write("imp.flesh", IMP);
    let big = folder.at("big.flesh");
    ends_with(0, &["set", &imp, "--height", "120m", "--out", &big]);
    let export = |unit: &str| {
        let out = folder.at(&format!("{unit}.obj"));
        let args = ["export", &big, "--lod", "2", "--out", &out, "--unit", unit];
        ends_with(0, &args);
        let text = folder.read(&format!("{unit}.obj"));
        let points = text.lines().filter_map(|line| line.strip_prefix("v "));
        let y = points.map(|p| p.split(' ').nth(1).unwrap().parse::<f32>().unwrap());
        let [low, high] = y.fold([f32::MAX, f32::MIN], |[low, high], y| {
            [low.min(y), high.max(y)]
        });
        high - low
    };
    assert!((export("m") - 120.0).abs() < 1.0);
    assert!((export("ft") - 393.7).abs() < 3.0);
    // Nobody could tell what that is.
    ends_with(2, &["set", &imp, "--height", "120", "--out", &big]);
    ends_with(2, &["export", &imp, "--unit", "yards"]);
}

#[test]
fn a_creature_goes_straight_into_an_unreal_project() {
    let folder = Folder::new("unreal");
    let imp = folder.write("my imp.flesh", IMP);
    let project = folder.write("Game.uproject", "{}");
    let send = [
        "export",
        &imp,
        "--send-to",
        &project,
        "--texture-size",
        "64",
    ];
    ends_with(0, &send);
    let there = |file: &str| folder.0.join("Saved/FleshCarver/my_imp").join(file);
    for file in [
        "ready",
        "my_imp.fbx",
        "my_imp_textures/my_imp_skin_color.png",
    ] {
        assert!(there(file).is_file(), "{file}");
    }
    assert!(
        folder
            .0
            .join("Plugins/FleshCarver/FleshCarver.uplugin")
            .is_file()
    );
    let out = folder.at("out.fbx");
    ends_with(2, &["export", &imp, "--send-to", &project, "--out", &out]);
}

#[test]
fn a_creature_goes_straight_into_a_godot_project() {
    let folder = Folder::new("godot");
    let imp = folder.write("my imp.flesh", IMP);
    let project = folder.write("project.godot", "config_version=5\n");
    let send = [
        "export",
        &imp,
        "--send-to",
        &project,
        "--texture-size",
        "64",
    ];
    ends_with(0, &send);
    for file in [
        ".flesh_carver/my_imp/ready",
        "creatures/my_imp/my_imp.glb",
        "creatures/my_imp/my_imp_textures/skin_color.png",
        "addons/flesh_carver/plugin.gd",
    ] {
        assert!(folder.0.join(file).is_file(), "{file}");
    }
    let text = std::fs::read_to_string(&project).unwrap();
    assert!(text.contains("res://addons/flesh_carver/plugin.cfg"));
    ends_with(2, &[&send[..], &["--unreal"]].concat());
    ends_with(2, &[&send[..], &["--unit", "cm"]].concat());
}

#[test]
fn a_creature_goes_straight_into_a_unity_project() {
    let folder = Folder::new("unity");
    let imp = folder.write("my imp.flesh", IMP);
    for part in ["Assets", "ProjectSettings"] {
        std::fs::create_dir_all(folder.0.join(part)).unwrap();
    }
    folder.write(
        "ProjectSettings/ProjectVersion.txt",
        "m_EditorVersion: 6000.3.2f1\n",
    );
    let project = folder.0.to_str().unwrap().to_owned();
    let send = [
        "export",
        &imp,
        "--send-to",
        &project,
        "--texture-size",
        "64",
    ];
    ends_with(0, &send);
    let inbox = folder.0.join(".FleshCarver/my_imp");
    for file in ["ready", "my_imp.fbx", "my_imp_textures/skin_color.png"] {
        assert!(inbox.join(file).is_file(), "{file}");
    }
    // Metal, light in folds and how smooth it is, as Unity has them.
    let surface = std::fs::read(inbox.join("my_imp_textures/skin_surface.png")).unwrap();
    assert_eq!(surface[25], 6, "that is red, green, blue and alpha");
    assert!(
        folder
            .0
            .join("Assets/FleshCarver/Editor/FleshCarver.cs")
            .is_file()
    );
}
