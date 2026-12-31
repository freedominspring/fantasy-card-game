use std::fs;
use std::path::PathBuf;

// Generate the index from the files that ship in both platform binaries.
// Embedding them also works without a working directory or filesystem access.
fn index_sounds() {
    let directory = "../../data/sfx";
    println!("cargo:rerun-if-changed={directory}");
    let mut names = Vec::new();
    for entry in fs::read_dir(directory).expect("sound directory") {
        let path = entry.expect("sound file").path();
        if path.extension().and_then(|ext| ext.to_str()) == Some("wav") {
            let key = path.file_stem().unwrap().to_str().unwrap().to_owned();
            assert!(key.bytes().all(|c| c.is_ascii_lowercase() || c == b'_'));
            names.push(key);
        }
    }
    names.sort_unstable();
    let mut table = String::from("&[\n");
    for name in names {
        table.push_str(&format!(
            r#"    ("{name}", include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/sfx/{name}.wav"))),
"#
        ));
    }
    table.push(']');
    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    fs::write(out.join("sounds.rs"), table).expect("write sound index");
}

fn main() {
    index_sounds();
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(feature = "gui")]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=ui/game.ico");
        winresource::WindowsResource::new()
            .set_icon("ui/game.ico")
            .set("ProductName", "Fantasy Card Game")
            .set("FileDescription", "Fantasy Card Game")
            .set("CompanyName", "Melodium House")
            .compile_for("fantasy-card-game")
            .expect("could not embed the Windows game icon");
    }

    // NativeActivity gives winit the only input queue. Split gamepad events out
    // before winit 0.30 treats joystick movement as a touch at the top left.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android")
        && std::env::var_os("CARGO_FEATURE_GUI").is_some()
    {
        println!("cargo:rustc-link-arg-cdylib=-Wl,--wrap=AInputQueue_getEvent");
    }
}
