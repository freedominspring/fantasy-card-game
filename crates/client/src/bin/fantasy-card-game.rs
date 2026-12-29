//! Fantasy Card Game — Desktop Binary Entry Point (Windows / Linux).
//!
//! By Melodium House (https://MelodiumHouse.com) — MIT License.

use fcg_client::app::{run_app, run_headless_smoke_test};
use fcg_client::layout::DeviceFormFactor;

fn main() {
    let args: Vec<String> = std::env::args().collect();

    // Headless smoke-test mode for CI / release verification without a display server
    if args.iter().any(|a| a == "--smoke-test") {
        run_headless_smoke_test();
        return;
    }

    let form_factor = if args.iter().any(|a| a == "--tv") {
        DeviceFormFactor::AndroidTv
    } else if args.iter().any(|a| a == "--portrait") {
        DeviceFormFactor::Handheld
    } else {
        DeviceFormFactor::DesktopWindow
    };

    let (win_w, win_h) = if args.iter().any(|a| a == "--portrait") {
        (430.0_f32, 900.0_f32)
    } else if form_factor == DeviceFormFactor::AndroidTv {
        (1280.0_f32, 720.0_f32)
    } else {
        (1280.0_f32, 800.0_f32)
    };

    run_app(form_factor, Some((win_w, win_h)));
}
