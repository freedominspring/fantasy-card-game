//! Responsive layout profiles for Portrait Phone, Landscape Phone, and Android TV (10-foot UI).
//!
//! Layout selection responds live to viewport orientation changes without resetting
//! match state, focus target, or pending animations.

use crate::input::InputMode;

/// Device form factor reported by the Android host (Phone/Tablet vs. Android TV Leanback).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceFormFactor {
    Handheld,
    AndroidTv,
    /// Windows / Desktop resizable landscape window or fullscreen.
    DesktopWindow,
}

/// The three supported UI layout profiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutProfile {
    /// Vertical phone: hand fanned along the bottom, stacked battlefield rows, collapsible stack overlay.
    PortraitPhone,
    /// Horizontal phone/tablet: hand along the bottom, wider battlefield, side panel for stack & log.
    LandscapePhone,
    /// Android TV / 10-foot UI: landscape, larger cards & typography, ~5% overscan safe-area margins,
    /// controller/D-pad remote-first focus navigation, zero hover or touch reliance.
    AndroidTv,
}

/// Computed layout metrics consumed by the 2D renderer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayoutSpec {
    pub profile: LayoutProfile,
    pub viewport_w: u32,
    pub viewport_h: u32,
    /// Safe-area margin fraction on each edge (0.05 = 5% for TV overscan; 0.01 for phones).
    pub safe_margin_ratio: f32,
    /// Relative typography & card-frame scale factor (1.35x on 10-foot TV UI).
    pub ui_scale: f32,
    /// Whether to show the dedicated right-hand stack & action-log side panel.
    pub show_side_panel: bool,
    /// Whether hand cards render in a compact curved fan (portrait) vs. horizontal row.
    pub hand_fan_mode: bool,
    /// Default preferred input mode when this profile activates.
    pub default_input_mode: InputMode,
}

impl LayoutSpec {
    /// Choose the appropriate layout profile from viewport dimensions and device form factor.
    pub fn compute(viewport_w: u32, viewport_h: u32, form_factor: DeviceFormFactor) -> Self {
        match form_factor {
            DeviceFormFactor::DesktopWindow => Self {
                profile: LayoutProfile::LandscapePhone,
                viewport_w,
                viewport_h,
                safe_margin_ratio: 0.01,
                ui_scale: 1.0,
                show_side_panel: true,
                hand_fan_mode: false,
                default_input_mode: InputMode::MouseKeyboard,
            },
            DeviceFormFactor::AndroidTv => Self {
                profile: LayoutProfile::AndroidTv,
                viewport_w,
                viewport_h,
                safe_margin_ratio: 0.05, // ~5% TV overscan safe area
                ui_scale: 1.35,          // Larger 10-foot cards & typography
                show_side_panel: true,
                hand_fan_mode: false,
                default_input_mode: InputMode::Gamepad,
            },
            DeviceFormFactor::Handheld => {
                if viewport_h > viewport_w {
                    Self {
                        profile: LayoutProfile::PortraitPhone,
                        viewport_w,
                        viewport_h,
                        safe_margin_ratio: 0.015,
                        ui_scale: 1.0,
                        show_side_panel: false,
                        hand_fan_mode: true,
                        default_input_mode: InputMode::Touch,
                    }
                } else {
                    Self {
                        profile: LayoutProfile::LandscapePhone,
                        viewport_w,
                        viewport_h,
                        safe_margin_ratio: 0.015,
                        ui_scale: 1.0,
                        show_side_panel: true,
                        hand_fan_mode: false,
                        default_input_mode: InputMode::Touch,
                    }
                }
            }
        }
    }

    /// Compute usable inner rectangle `(x, y, width, height)` after applying safe-area margins.
    pub fn safe_rect(&self) -> (f32, f32, f32, f32) {
        let mx = (self.viewport_w as f32) * self.safe_margin_ratio;
        let my = (self.viewport_h as f32) * self.safe_margin_ratio;
        (
            mx,
            my,
            (self.viewport_w as f32) - 2.0 * mx,
            (self.viewport_h as f32) - 2.0 * my,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_portrait_landscape_and_android_tv_profiles() {
        let portrait = LayoutSpec::compute(1080, 2400, DeviceFormFactor::Handheld);
        assert_eq!(portrait.profile, LayoutProfile::PortraitPhone);
        assert!(portrait.hand_fan_mode);
        assert!(!portrait.show_side_panel);
        assert_eq!(portrait.default_input_mode, InputMode::Touch);

        let landscape = LayoutSpec::compute(2400, 1080, DeviceFormFactor::Handheld);
        assert_eq!(landscape.profile, LayoutProfile::LandscapePhone);
        assert!(!landscape.hand_fan_mode);
        assert!(landscape.show_side_panel);

        let tv = LayoutSpec::compute(1920, 1080, DeviceFormFactor::AndroidTv);
        assert_eq!(tv.profile, LayoutProfile::AndroidTv);
        assert!((tv.safe_margin_ratio - 0.05).abs() < 1e-6);
        assert!(tv.ui_scale > 1.25);
        assert_eq!(tv.default_input_mode, InputMode::Gamepad);
        let (x, y, w, h) = tv.safe_rect();
        assert!((x - 96.0).abs() < 0.5);
        assert!((y - 54.0).abs() < 0.5);
        assert!((w - 1728.0).abs() < 0.5);
        assert!((h - 972.0).abs() < 0.5);
    }
}
