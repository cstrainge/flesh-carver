//! Puts the icon into the program file on Windows, where Explorer and the task bar look for it.

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=icon/windows.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut resource = winresource::WindowsResource::new();
    resource.set_icon_with_id("icon/windows.ico", "1");
    // Needs the Windows SDK. The program runs without it, so that is no reason to stop.
    if let Err(error) = resource.compile() {
        println!("cargo::warning=the program file gets no icon: {error}");
    }
}
