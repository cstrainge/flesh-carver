//! Puts the icon into the program file on Windows, where Explorer and the task bar look for it,
//! and tells the program which commit it is, for its title bar and
//! for recordings.

use std::process::Command;

const ICON: &str = "icon/windows.ico";

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed={ICON}");
    println!(
        "cargo::rustc-env=FLESH_BUILD={}",
        commit().unwrap_or_default()
    );
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut resource = winresource::WindowsResource::new();
    resource.set_icon_with_id(ICON, "1");
    // What the task manager, "Open with" and the file's properties say.
    resource.set("ProductName", "Flesh Carver");
    resource.set("FileDescription", "Flesh Carver");
    resource.set(
        "LegalCopyright",
        "Copyright © 2026 The FleshCarver contributors. MIT or Apache 2.0.",
    );
    // Needs the Windows SDK. The program runs without it, so that is no reason to stop.
    if let Err(error) = resource.compile() {
        println!("cargo::warning=the program file gets no icon: {error}");
    }
}

/// The commit that is checked out, with a plus if something was changed since. Without git
/// nobody knows.
fn commit() -> Option<String> {
    // Cargo writes this file into a package. Git could only tell about a repository that the
    // package happens to be in.
    if let Ok(package) = std::fs::read_to_string(".cargo_vcs_info.json") {
        let (_, commit) = package.split_once("\"sha1\": \"")?;
        let commit = commit.get(..10)?.to_owned();
        let is_changed = package.contains("\"dirty\": true");
        return Some(if is_changed { commit + "+" } else { commit });
    }
    let git = |args: &[&str]| {
        let output = Command::new("git").args(args).output().ok()?;
        let text = String::from_utf8(output.stdout).ok()?;
        output.status.success().then(|| text.trim().to_owned())
    };
    // Every commit, checkout and pull adds a line there.
    let log = git(&["rev-parse", "--git-path", "logs/HEAD"])?;
    println!("cargo::rerun-if-changed={log}");
    let commit = git(&["rev-parse", "--short=10", "HEAD"])?;
    let is_changed = !git(&["status", "--porcelain", "--untracked-files=no"])?.is_empty();
    Some(if is_changed { commit + "+" } else { commit })
}
