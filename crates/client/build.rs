fn main() {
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
