//! Interactive UI stays inside Android's visible surface. Scenery and effects
//! still use the complete window so their global coordinates match the cards.
use super::*;
use bevy::window::PrimaryWindow;

#[derive(Default, Clone, Copy, Debug, PartialEq)]
pub(super) struct Insets {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}

impl Insets {
    // NativeActivity reports physical *bounds*, not distances from the edges.
    // A rectangle from the previous orientation can survive a resize briefly.
    #[cfg(any(target_os = "android", test))]
    fn from_android(size: UVec2, scale: f32, rect: [i32; 4]) -> Self {
        let [left, top, right, bottom] = rect;
        if left < 0
            || top < 0
            || right <= left
            || bottom <= top
            || right as u32 > size.x
            || bottom as u32 > size.y
            || !scale.is_finite()
            || scale <= 0.
        {
            return Self {
                bottom: 48.,
                ..default()
            };
        }
        Self {
            left: left as f32 / scale,
            top: top as f32 / scale,
            right: (size.x - right as u32) as f32 / scale,
            bottom: (size.y - bottom as u32) as f32 / scale,
        }
    }

    #[cfg(target_os = "android")]
    fn current(window: &Window) -> Self {
        let rect = bevy::window::ANDROID_APP.get().map(|activity| {
            let r = activity.content_rect();
            [r.left, r.top, r.right, r.bottom]
        });
        Self::from_android(
            window.physical_size(),
            window.scale_factor(),
            rect.unwrap_or_default(),
        )
    }

    #[cfg(not(target_os = "android"))]
    fn current(_: &Window) -> Self {
        Self::default()
    }

    fn bounds(mut self, size: Vec2, pad: f32, handheld: bool) -> Rect {
        if handheld {
            // Gesture navigation may reserve no system bar at all. Use a
            // minimum gutter plus ordinary UI padding on either landscape edge.
            self.left = self.left.max(16.);
            self.right = self.right.max(16.);
            self.bottom = self.bottom.max(24.);
        }
        let min = Vec2::new(self.left, self.top) + pad;
        let max = size - Vec2::new(self.right, self.bottom) - pad;
        Rect {
            min,
            max: max.max(min + Vec2::ONE),
        }
    }
}

impl GameAppState {
    pub(super) fn ui_bounds(&self) -> Rect {
        let mut bounds = self.safe_bounds();
        bounds.max.y = (bounds.max.y - console::footer_height(self)).max(bounds.min.y + 1.);
        bounds
    }

    pub(super) fn safe_bounds(&self) -> Rect {
        self.insets.bounds(
            self.viewport.into(),
            (self.viewport.0 * self.layout.safe_margin_ratio).max(12.),
            self.form_factor == DeviceFormFactor::Handheld,
        )
    }
}

// winit does not emit WindowResized when only the system bars change.
pub(super) fn update(windows: Query<&Window, With<PrimaryWindow>>, mut app: ResMut<GameAppState>) {
    let Ok(window) = windows.get_single() else {
        return;
    };
    let size = window.size();
    if size.min_element() <= 0. {
        return;
    }
    let insets = Insets::current(window);
    if app.viewport != size.into() || app.insets != insets {
        app.viewport = size.into();
        app.insets = insets;
        app.layout = LayoutSpec::compute(size.x as u32, size.y as u32, app.form_factor);
        app.nav.follow = app.nav.visible;
        app.dirty = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_rect_uses_density_and_either_landscape_navigation_edge() {
        let size = UVec2::new(2400, 1080);
        let logical = size.as_vec2() / 3.;
        for (coords, expected) in [
            ([144, 72, 2400, 1080], Rect::new(60., 36., 772., 324.)),
            ([0, 72, 2256, 1080], Rect::new(28., 36., 740., 324.)),
        ] {
            assert_eq!(
                Insets::from_android(size, 3., coords).bounds(logical, 12., true),
                expected
            );
        }
    }

    #[test]
    fn three_button_and_gesture_navigation_keep_a_bottom_gap() {
        let size = UVec2::new(1080, 2400);
        for (bottom, expected) in [(2256, 740.), (2400, 764.)] {
            let insets = Insets::from_android(size, 3., [0, 0, 1080, bottom]);
            assert_eq!(
                insets.bounds(size.as_vec2() / 3., 12., true).max.y,
                expected
            );
        }
        for stale in [[0; 4], [0, 0, 2400, 1080]] {
            let area = Insets::from_android(size, 3., stale).bounds(size.as_vec2() / 3., 12., true);
            assert_eq!(area, Rect::new(28., 12., 332., 740.));
        }
    }
}
