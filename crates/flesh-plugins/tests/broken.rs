//! What happens to the app when a plugin goes wrong: nothing.

use std::{
    path::Path,
    time::{Duration, Instant},
};

use flesh_plugins::{Plugin, Step, Way};
use serde_json::{Value, json};

const IMAGE: Duration = Duration::from_millis(4);

fn broken() -> Plugin {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/broken");
    let host = env!("CARGO_BIN_EXE_plugin-host").into();
    Plugin::open(&folder, Some(host), Way::Process).expect("opens")
}

fn tell(plugin: &mut Plugin, command: &str) {
    let what = json!({ "is": "run", "command": command, "inputs": {} });
    plugin.tell(&what).expect("hears");
}

fn finish(plugin: &mut Plugin, command: &str) -> Step {
    tell(plugin, command);
    plugin.go_on(Duration::from_secs(60), |_| Ok(json!(1)))
}

#[test]
fn an_endless_loop_holds_up_no_image_and_can_be_stopped() {
    let mut plugin = broken();
    for command in ["forever", "asks"] {
        tell(&mut plugin, command);
        let mut times = Vec::new();
        for _ in 0..250 {
            let start = Instant::now();
            assert_eq!(plugin.go_on(IMAGE, |_| Ok(json!(1))), Step::Working);
            times.push(start.elapsed());
        }
        times.sort();
        let (most, worst) = (times[times.len() * 9 / 10], times[times.len() - 1]);
        println!("{command}: {most:?} per image and at most {worst:?}, of {IMAGE:?} given");
        // A computer that does much else at the same time can be late now and then.
        assert!(most < 4 * IMAGE, "{most:?}");
        let start = Instant::now();
        plugin.stop();
        println!("stopped in {:?}", start.elapsed());
    }
    assert_eq!(finish(&mut plugin, "fine"), Step::Done(json!(1)));
}

#[test]
fn whatever_goes_wrong_is_told_and_the_next_run_works() {
    let mut plugin = broken();
    for (command, says) in [("throws", "oh no"), ("deep", "call stack"), ("hog", "")] {
        let start = Instant::now();
        let Step::Failed(why) = finish(&mut plugin, command) else {
            panic!("{command} worked");
        };
        println!("{command}, after {:?}: {why}", start.elapsed());
        assert!(why.contains(says), "{why}");
        assert_eq!(finish(&mut plugin, "fine"), Step::Done(json!(1)));
    }
}

#[test]
fn it_has_no_way_to_files_or_the_network() {
    let mut plugin = broken();
    assert_eq!(finish(&mut plugin, "escapes"), Step::Done(json!([])));
    assert_eq!(
        finish(&mut plugin, "fetches"),
        Step::Done(json!("undefined"))
    );
    // It answers with a promise, which nobody waits for, so it is only refused in the import.
    println!("{:?}", finish(&mut plugin, "outside"));
    let _ = Value::Null;
}
