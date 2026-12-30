// NativeActivity gives winit the only input queue. Split gamepad events out
// before winit 0.30 treats joystick movement as a touch at the top left.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android")
        && std::env::var_os("CARGO_FEATURE_GUI").is_some()
    {
        println!("cargo:rustc-link-arg-cdylib=-Wl,--wrap=AInputQueue_getEvent");
    }
}
